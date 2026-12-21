#include <stddef.h>
#include <stdint.h>

#include "lua.h"
#include "lauxlib.h"

typedef void (*xray_log_fn)(void *, const char *, size_t);
typedef uint32_t (*xray_time_fn)(void *);
typedef int (*xray_vfs_read_fn)(void *, const char *, size_t, const char **, size_t *);

void xray_rust_log(void *, const char *, size_t);
uint32_t xray_rust_time_global(void *);
uint32_t xray_rust_time_global_async(void *);
int xray_rust_vfs_read(void *, const char *, size_t, const char **, size_t *);
int xray_rust_load_script(
    void *, const char *, size_t, const char **, size_t *, const char **, size_t *);

typedef struct xray_script_call {
    const char *source;
    size_t source_len;
    const char *name;
} xray_script_call;

static int protected_load_and_run(lua_State *L)
{
    xray_script_call *call = (xray_script_call *)lua_touserdata(L, 1);
    int status = luaL_loadbuffer(L, call->source, call->source_len, call->name);
    if (status != 0)
        return lua_error(L);
    status = lua_pcall(L, 0, 0, 0);
    if (status != 0)
        return lua_error(L);
    return 0;
}

int xray_lua_exec_buffer(lua_State *L, const char *source, size_t source_len, const char *name)
{
    xray_script_call call = { source, source_len, name };
    return lua_cpcall(L, protected_load_and_run, &call);
}

typedef struct xray_squad_spawn {
    const char *section;
    float x, y, z;
    uint32_t level_vertex;
    uint16_t game_vertex;
    uint16_t *id;
} xray_squad_spawn;

static int protected_spawn_squad(lua_State *L)
{
    xray_squad_spawn *spawn = (xray_squad_spawn *)lua_touserdata(L, 1);
    lua_getfield(L, LUA_REGISTRYINDEX, "xray.engine.create_squad");
    lua_pushstring(L, spawn->section);
    lua_pushnumber(L, spawn->x);
    lua_pushnumber(L, spawn->y);
    lua_pushnumber(L, spawn->z);
    lua_pushnumber(L, spawn->level_vertex);
    lua_pushinteger(L, spawn->game_vertex);
    lua_call(L, 6, 1);
    if (lua_isnil(L, -1))
        return luaL_error(L, "ALife could not create squad '%s'", spawn->section);
    lua_getfield(L, -1, "id");
    *spawn->id = (uint16_t)luaL_checkinteger(L, -1);
    return 0;
}

int xray_lua_spawn_squad(lua_State *L, const char *section, float x, float y, float z,
                        uint32_t level_vertex, uint16_t game_vertex, uint16_t *id)
{
    xray_squad_spawn spawn = {section, x, y, z, level_vertex, game_vertex, id};
    return lua_cpcall(L, protected_spawn_squad, &spawn);
}

static int protected_call_global(lua_State *L)
{
    const char *name = (const char *)lua_touserdata(L, 1);
    lua_getfield(L, LUA_GLOBALSINDEX, name);
    if (lua_type(L, -1) != LUA_TFUNCTION)
        return luaL_error(L, "global '%s' is not a function", name);
    int status = lua_pcall(L, 0, 0, 0);
    if (status != 0)
        return lua_error(L);
    return 0;
}

int xray_lua_call_global(lua_State *L, const char *name)
{
    return lua_cpcall(L, protected_call_global, (void *)name);
}

static void *binding_host(lua_State *L)
{
    return lua_touserdata(L, lua_upvalueindex(1));
}

static int binding_log(lua_State *L)
{
    size_t len = 0;
    const char *message = lua_tolstring(L, 1, &len);
    if (message != NULL)
        xray_rust_log(binding_host(L), message, len);
    return 0;
}

static int binding_time_global(lua_State *L)
{
    lua_pushinteger(L, (lua_Integer)xray_rust_time_global(binding_host(L)));
    return 1;
}

static int binding_time_global_async(lua_State *L)
{
    lua_pushinteger(L, (lua_Integer)xray_rust_time_global_async(binding_host(L)));
    return 1;
}

static int binding_vfs_read(lua_State *L)
{
    size_t path_len = 0;
    const char *path = lua_tolstring(L, 1, &path_len);
    const char *data = NULL;
    size_t data_len = 0;
    if (path != NULL && xray_rust_vfs_read(binding_host(L), path, path_len, &data, &data_len))
        lua_pushlstring(L, data, data_len);
    else
        lua_pushnil(L);
    return 1;
}

void xray_rust_namespace_finished(void *, const char *, int, const char *);

static int namespace_error(lua_State *L)
{
    const char *reason = lua_type(L, 1) == LUA_TSTRING ? lua_tostring(L, 1) : luaL_typename(L, 1);
    luaL_traceback(L, L, reason, 1);
    return 1;
}

static int auto_load(lua_State *L)
{
    if (!lua_istable(L, 1) || lua_type(L, 2) != LUA_TSTRING)
        return 0;
    void *host = binding_host(L);
    size_t module_len = 0, source_len = 0, name_len = 0;
    const char *module = lua_tolstring(L, 2, &module_len);
    const char *source = NULL, *name = NULL;
    int status = xray_rust_load_script(host, module, module_len, &source, &source_len, &name, &name_len);
    if (status < 0)
        return luaL_error(L, "Rust script loader failed for '%s'", module);
    if (status == 1) {
        lua_pushcfunction(L, namespace_error);
        int result = luaL_loadbuffer(L, source, source_len, name);
        if (!result)
            result = lua_pcall(L, 0, 0, -2);
        // module is rooted at stack slot 2. Nested imports may have replaced source/name.
        xray_rust_namespace_finished(host, module, result, result ? lua_tostring(L, -1) : NULL);
        if (result) {
            // The namespace header publishes 'this' before the script body runs.
            lua_pushvalue(L, 2);
            lua_pushnil(L);
            lua_rawset(L, 1);
            lua_pushnil(L);
            return 1;
        }
    }
    lua_pushvalue(L, 2);
    lua_rawget(L, 1);
    return 1;
}

void xray_rust_export(void *, const char *, const char *);

static int protected_install_auto_loader(lua_State *L)
{
    void *host = lua_touserdata(L, 1);
    // Snapshot the actual globals without invoking __index or loading scripts.
    lua_pushnil(L);
    while (lua_next(L, LUA_GLOBALSINDEX)) {
        if (lua_type(L, -2) == LUA_TSTRING)
            xray_rust_export(host, lua_tostring(L, -2), luaL_typename(L, -1));
        lua_pop(L, 1);
    }
    luaL_newmetatable(L, "XRAY_AutoLoadMetaTable");
    lua_pushliteral(L, "__index");
    lua_pushlightuserdata(L, host);
    lua_pushcclosure(L, auto_load, 1);
    lua_settable(L, -3);

    lua_getglobal(L, "_G");
    luaL_getmetatable(L, "XRAY_AutoLoadMetaTable");
    lua_setmetatable(L, -2);
    return 0;
}

static void set_binding(lua_State *L, void *host, lua_CFunction function, const char *name)
{
    lua_pushlightuserdata(L, host);
    lua_pushcclosure(L, function, 1);
    lua_setfield(L, LUA_GLOBALSINDEX, name);
}

typedef struct xray_script_host {
    void *host;
} xray_script_host;

static int protected_initialize(lua_State *L)
{
    xray_script_host *context = (xray_script_host *)lua_touserdata(L, 1);
    luaL_openlibs(L);
    set_binding(L, context->host, binding_log, "log");
    set_binding(L, context->host, binding_time_global, "time_global");
    set_binding(L, context->host, binding_time_global_async, "time_global_async");
    set_binding(L, context->host, binding_vfs_read, "xray_vfs_read");
    return 0;
}

int xray_lua_initialize(lua_State *L, void *host)
{
    xray_script_host context = { host };
    return lua_cpcall(L, protected_initialize, &context);
}

int xray_lua_install_auto_loader(lua_State *L, void *host)
{
    return lua_cpcall(L, protected_install_auto_loader, host);
}

void xray_rust_ui_texture(void *, const char *, const float *, const float *, unsigned, int);
void xray_rust_ui_text(void *, const char *, const char *, const float *, unsigned, const char *);

static void ui_rect(lua_State *L, int first, float rect[4])
{
    for (int i = 0; i < 4; ++i)
        rect[i] = (float)luaL_checknumber(L, first + i);
}

static int emit_texture(lua_State *L)
{
    const char *name = luaL_checkstring(L, 1);
    float rect[4], source[4];
    ui_rect(L, 2, rect);
    ui_rect(L, 6, source);
    unsigned color = (unsigned)luaL_checkinteger(L, 10);
    xray_rust_ui_texture(binding_host(L), name, rect, source, color, lua_toboolean(L, 11));
    return 0;
}

static int emit_text(lua_State *L)
{
    const char *text = luaL_checkstring(L, 1);
    const char *font = luaL_checkstring(L, 2);
    float rect[4];
    ui_rect(L, 3, rect);
    unsigned color = (unsigned)luaL_checkinteger(L, 7);
    const char *align = luaL_checkstring(L, 8);
    xray_rust_ui_text(binding_host(L), text, font, rect, color, align);
    return 0;
}

void xray_rust_ui_frame_line(void *, const char *, const float *, unsigned, int);

static int emit_frame_line(lua_State *L)
{
    const char *name = luaL_checkstring(L, 1);
    float rect[4];
    ui_rect(L, 2, rect);
    unsigned color = (unsigned)luaL_checkinteger(L, 6);
    xray_rust_ui_frame_line(binding_host(L), name, rect, color, lua_toboolean(L, 7));
    return 0;
}

static int protected_collect_ui(lua_State *L)
{
    void *host = lua_touserdata(L, 1);
    lua_getfield(L, LUA_REGISTRYINDEX, "xray.ui.collect");
    lua_pushlightuserdata(L, host);
    lua_pushcclosure(L, emit_texture, 1);
    lua_pushlightuserdata(L, host);
    lua_pushcclosure(L, emit_text, 1);
    lua_pushlightuserdata(L, host);
    lua_pushcclosure(L, emit_frame_line, 1);
    lua_call(L, 3, 0);
    return 0;
}

int xray_lua_collect_ui(lua_State *L, void *host)
{
    return lua_cpcall(L, protected_collect_ui, host);
}

typedef struct {
    const char *method;
    const char *control;
    int paused, event;
    float x,y;
} ui_call;

static int protected_ui_call(lua_State *L)
{
    ui_call *call = (ui_call *)lua_touserdata(L, 1);
    lua_getfield(L, LUA_REGISTRYINDEX, "xray.ui.dispatch");
    lua_pushstring(L, call->method);
    lua_pushboolean(L, call->paused);
    if (call->control) {
        lua_pushstring(L, call->control);
        lua_pushinteger(L, call->event);
    } else if (call->event >= 0) {
        lua_pushnumber(L, call->x);
        if (call->event < 10)
            lua_pushnumber(L, call->y);
        lua_pushinteger(L, call->event);
    } else if (call->event == -2) {
        lua_pushnumber(L, call->x);
        lua_pushnumber(L, call->y);
    }
    lua_call(L, lua_gettop(L) - 2, 0);
    return 0;
}

int xray_lua_ui_call(lua_State *L, const char *method, const char *control, int paused, int event, float x, float y)
{
    ui_call call = {method, control, paused, event, x, y};
    return lua_cpcall(L, protected_ui_call, &call);
}

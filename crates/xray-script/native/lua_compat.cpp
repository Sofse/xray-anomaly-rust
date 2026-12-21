#include "lua.hpp"
#include "script_additional_libs.h"
#include "luabind.hpp"
#include <luabind/object.hpp>
#include <luabind/error.hpp>
#include <luabind/operator.hpp>
#include <luabind/out_value_policy.hpp>
#include <luabind/raw_policy.hpp>
#include <luabind/return_reference_to_policy.hpp>
#include <algorithm>
#include <array>
#include <cstdlib>
#include <ctime>
#include <vector>
#include <set>
#include <string>
#include <cstring>
#include <cctype>
#include <cstdint>
#include <cstdio>

extern "C" {
#include "lfs.h"
#include "lmarshal.h"
}

struct ScriptSquadRegistration {
    uint16_t id;
    int creator;
    int script_clsid;
};

struct ScriptSquadLocation {
    float position[3];
    uint32_t level_vertex;
    uint16_t game_vertex;
    uint8_t online;
};

extern "C" {
void *xray_rust_xml_open(void *, const char *, const char *);
void xray_rust_xml_drop(void *);
int xray_rust_xml_node(void *, const char *, int, int);
int xray_rust_xml_count(void *, const char *, int, const char *);
const char *xray_rust_xml_read(void *, const char *, int, const char *);
const char *xray_rust_translate_string(void *, const char *);
uint32_t xray_rust_device_value(void *, int);
void xray_rust_device_set_paused(void *, int);
uint32_t xray_rust_time_global(void *);
int xray_rust_level_present(void *);
int xray_rust_alife_active(void *);
int xray_rust_create_script_squad(void *, const char *, float, float, float, uint32_t, uint16_t, ScriptSquadRegistration *);
void xray_rust_finish_script_squad(void *, uint16_t, int);
int xray_rust_change_script_squad_member(void *, uint16_t, uint16_t, int, ScriptSquadLocation *);
int xray_rust_community_relation(void *, const char *, const char *);
void xray_rust_set_community_relation(void *, const char *, const char *, int);
int xray_rust_dik_to_bind(void *, int);
int xray_rust_bind_to_dik(void *, int, int);
int xray_rust_binding_edit(void *, int, const char *, int, int);
int xray_rust_main_menu_available(void *);
const char *xray_rust_main_menu_player_name(void *);
const char *xray_rust_update_path(void *,const char *,const char *);
int xray_rust_ini_write(void *,const char *,const char *,const char *,int);
int xray_rust_weapon_change(void *, uint16_t, const char *, const char *, float);
int xray_rust_ini_save_as(void *, void *, const char *);
void *xray_rust_spawn_ini(const char *);
void *xray_rust_ini_open(void *, const char *);
void xray_rust_ini_drop(void *);
void xray_rust_ini_drop_with_save(void *, void *);
void xray_rust_ini_set_save_at_end(void *, int);
void xray_rust_ini_set_read_only(void *, int);
const char *xray_rust_ini_key(void *, const char *, size_t);
int xray_rust_ini_section_exists(void *, const char *);
int xray_rust_ini_line_exists(void *, const char *, const char *);
const char *xray_rust_ini_value(void *, const char *, const char *);
size_t xray_rust_ini_section_count(void *);
const char *xray_rust_ini_section_at(void *, size_t);
size_t xray_rust_ini_line_count(void *, const char *);
int xray_rust_console_execute(void *, const char *);
int xray_rust_console_get_float(void *, const char *, float *);
const char *xray_rust_console_get_string(void *, const char *);
void xray_rust_luabind_log(void *, const char *, size_t);
void xray_rust_object_factory_missing(void *, const char *, const char *);
int xray_rust_object_factory_add(void *, const char *, const char *, const char *, const char *, int, int);
int xray_rust_object_factory_script_clsid(void *, const char *);
}

namespace {

char luabind_host_registry_key;

void log_luabind_message(lua_State *L, int index, const char *prefix)
{
    size_t message_length = 0;
    const char *message = lua_tolstring(L, index, &message_length);
    lua_pushlightuserdata(L, &luabind_host_registry_key);
    lua_rawget(L, LUA_REGISTRYINDEX);
    void *host = lua_touserdata(L, -1);
    lua_pop(L, 1);
    if (host)
    {
        const char *text = message ? message : "(non-string Lua error object)";
        xray_rust_luabind_log(host, text, message ? message_length : std::strlen(text));
    }
    else
    {
        std::fprintf(stderr, "%s%s\n", prefix, message ? message : "(non-string Lua error object)");
    }
}

void luabind_error_callback(lua_State *L)
{
    log_luabind_message(L, -1, "Luabind: ");
}

void luabind_error_callback_not_crash(lua_State *L)
{
    log_luabind_message(L, -1, "Luabind non-fatal binding error: ");
}

void luabind_cast_failed_callback(lua_State *L, LUABIND_TYPE_INFO info)
{
    lua_pushlightuserdata(L, &luabind_host_registry_key);
    lua_rawget(L, LUA_REGISTRYINDEX);
    void *host = lua_touserdata(L, -1);
    lua_pop(L, 1);
    const char *type_name = info ? info->name() : "unknown type";
    char message[512];
    std::snprintf(message, sizeof(message), "Luabind cast failed for %s", type_name);
    if (host)
        xray_rust_luabind_log(host, message, std::strlen(message));
    else
        std::fprintf(stderr, "%s\n", message);
}

int luabind_pcall_callback(lua_State *L)
{
    log_luabind_message(L, 1, "Luabind call failed: ");
    lua_pushvalue(L, 1);
    return 1;
}

int lua_panic_callback(lua_State *L)
{
    log_luabind_message(L, -1, "Lua panic: ");
    return 0;
}

// `game.CTime` is the C++ xrTime userdata serialized by the stock `_G.script` bootstrap.
// Calendar arithmetic from xrGame/date_time.cpp by Dmitriy Iassenev. See the repository License.txt.
// The millisecond calendar arithmetic below is copied from xrGame/date_time.cpp; keeping the
// representation and `set`/`get` behavior exact lets Lua's __persist callback preserve SCOP/SCOC
// values without loading the rest of the gameplay-only `game` module.
class XrayScriptTime
{
public:
    XrayScriptTime() : m_time(0) {}
    XrayScriptTime(const XrayScriptTime &other) : m_time(other.m_time) {}

    bool operator<(const XrayScriptTime &other) const { return m_time < other.m_time; }
    bool operator>(const XrayScriptTime &other) const { return m_time > other.m_time; }
    bool operator>=(const XrayScriptTime &other) const { return m_time >= other.m_time; }
    bool operator<=(const XrayScriptTime &other) const { return m_time <= other.m_time; }
    bool operator==(const XrayScriptTime &other) const { return m_time == other.m_time; }
    XrayScriptTime operator+(const XrayScriptTime &other) const
    {
        XrayScriptTime result;
        result.m_time = m_time + other.m_time;
        return result;
    }
    XrayScriptTime operator-(const XrayScriptTime &other) const
    {
        XrayScriptTime result;
        result.m_time = m_time - other.m_time;
        return result;
    }
    float diffSec(const XrayScriptTime &other) const
    {
        if (m_time > other.m_time)
            return static_cast<float>(m_time - other.m_time) / 1000.0f;
        return -static_cast<float>(other.m_time - m_time) / 1000.0f;
    }
    void add(const XrayScriptTime &other) { m_time += other.m_time; }
    void sub(const XrayScriptTime &other)
    {
        if (m_time > other.m_time)
            m_time -= other.m_time;
        else
            m_time = 0;
    }
    void setHMS(int hours, int minutes, int seconds)
    {
        set(1, 1, 1, hours, minutes, seconds, 0);
    }
    void setHMSms(int hours, int minutes, int seconds, int milliseconds)
    {
        set(1, 1, 1, hours, minutes, seconds, milliseconds);
    }
    void set(int year, int month, int day, int hours, int minutes, int seconds, int milliseconds)
    {
        const uint64_t years_minus_1 = static_cast<uint64_t>(year - 1);
        const uint64_t extra_day = is_leap_year(static_cast<uint32_t>(year)) ? 1 : 0;
        uint64_t days = years_minus_1 * 365 + years_minus_1 / 4 - years_minus_1 / 100 + years_minus_1 / 400;
        if (month > 1) days += 31;
        if (month > 2) days += 28 + extra_day;
        if (month > 3) days += 31;
        if (month > 4) days += 30;
        if (month > 5) days += 31;
        if (month > 6) days += 30;
        if (month > 7) days += 31;
        if (month > 8) days += 31;
        if (month > 9) days += 30;
        if (month > 10) days += 31;
        if (month > 11) days += 30;
        days += static_cast<uint64_t>(day - 1);
        m_time = (((((days * 24 + static_cast<uint64_t>(hours)) * 60 +
                      static_cast<uint64_t>(minutes)) * 60 +
                    static_cast<uint64_t>(seconds)) * 1000) +
                  static_cast<uint64_t>(milliseconds));
    }
    void get(unsigned int &year, unsigned int &month, unsigned int &day,
             unsigned int &hours, unsigned int &minutes, unsigned int &seconds,
             unsigned int &milliseconds) const
    {
        uint64_t time = m_time;
        milliseconds = static_cast<unsigned int>(time % 1000); time /= 1000;
        seconds = static_cast<unsigned int>(time % 60); time /= 60;
        minutes = static_cast<unsigned int>(time % 60); time /= 60;
        hours = static_cast<unsigned int>(time % 24); time /= 24;
        const uint64_t p0 = time / (400 * 365 + 100 - 4 + 1);
        time -= p0 * (400 * 365 + 100 - 4 + 1);
        const uint64_t p1 = time / (100 * 365 + 25 - 1);
        time -= p1 * (100 * 365 + 25 - 1);
        const uint64_t p2 = time / (4 * 365 + 1);
        time -= p2 * (4 * 365 + 1);
        const uint64_t p3 = (time / 365 < 3) ? time / 365 : 3;
        time -= p3 * 365;
        year = static_cast<unsigned int>(400 * p0 + 100 * p1 + 4 * p2 + p3 + 1);
        ++time;
        const uint64_t leap = is_leap_year(year) ? 1 : 0;
        static const unsigned int month_days[] = {31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31};
        month = 1;
        for (unsigned int index = 0; index < 12; ++index)
        {
            const uint64_t days_in_month = month_days[index] + ((index == 1) ? leap : 0);
            if (time <= days_in_month)
                break;
            time -= days_in_month;
            ++month;
        }
        day = static_cast<unsigned int>(time);
    }

private:
    static bool is_leap_year(uint32_t year)
    {
        return (year % 400 == 0) || ((year % 4 == 0) && (year % 100 != 0));
    }
    uint64_t m_time;
};

class XrayScriptConsole
{
public:
    explicit XrayScriptConsole(void *host) : m_host(host) {}
    void *host() const { return m_host; }
private:
    void *m_host;
};

int resolve_script_userdata(lua_State *L, const char *qualified_name)
{
    if (!qualified_name || !*qualified_name)
        return LUA_NOREF;
    lua_getglobal(L, "_G");
    const char *segment = qualified_name;
    while (true)
    {
        const char *separator = std::strchr(segment, '.');
        const size_t length = separator ? static_cast<size_t>(separator - segment) : std::strlen(segment);
        if (length == 0 || !lua_istable(L, -1))
        {
            lua_pop(L, 1);
            return LUA_NOREF;
        }
        lua_pushlstring(L, segment, length);
        if (segment == qualified_name && separator)
            lua_gettable(L, -2); // process_file for a qualified creator only
        else
            lua_rawget(L, -2);
        lua_remove(L, -2);
        if (lua_isnil(L, -1))
        {
            lua_pop(L, 1);
            return LUA_NOREF;
        }
        if (!separator)
            break;
        segment = separator + 1;
    }
    const bool is_userdata = lua_type(L, -1) == LUA_TUSERDATA && luabind::detail::is_class_rep(L, -1);
    if (is_userdata) {
        // Keep the actual creator alive until this VM closes, even if its namespace changes.
        // Vendored Luabind has its own numeric registry allocator (src/ref.cpp).
        // Never mix its slots with LuaJIT's luaL_ref free list.
        lua_getfield(L, LUA_REGISTRYINDEX, "xray.factory.creators");
        lua_insert(L, -2);
        int ref = luaL_ref(L, -2);
        lua_pop(L, 1);
        return ref;
    }
    lua_pop(L, 1);
    return LUA_NOREF;
}

class XrayScriptObjectFactory
{
public:
    explicit XrayScriptObjectFactory(void *host) : m_host(host) {}

    static void finish_registration(lua_State *L, int result, int client, int server)
    {
        if (result == 0)
            return;
        lua_getfield(L, LUA_REGISTRYINDEX, "xray.factory.creators");
        if (client >= 0)
            luaL_unref(L, -1, client);
        if (server >= 0 && server != client)
            luaL_unref(L, -1, server);
        lua_pop(L, 1);
        luaL_error(L, "object_factory.register: %s", result == 2 ? "duplicate CLSID" :
                   result == 3 ? "duplicate script class name" : "invalid registration");
    }

    static void register_classes(lua_State *L, XrayScriptObjectFactory *self, const char *client, const char *server, const char *clsid, const char *script_clsid)
    {
        int c = resolve_script_userdata(L, client);
        // The offline monster factory can construct a real server object even
        // when this runtime has no matching client-side creature class.
        if (c < 0 && (!server || std::strcmp(server, "se_monster.se_monster") != 0))
        {
            xray_rust_object_factory_missing(self->m_host, client, "");
            return;
        }
        int s = resolve_script_userdata(L, server);
        if (s < 0)
        {
            if (c >= 0)
            {
                lua_getfield(L, LUA_REGISTRYINDEX, "xray.factory.creators");
                luaL_unref(L, -1, c);
                lua_pop(L, 1);
            }
            xray_rust_object_factory_missing(self->m_host, "", server);
            return;
        }
        int result = xray_rust_object_factory_add(self->m_host, client, server, clsid, script_clsid, c, s);
        finish_registration(L, result, c, s);
    }

    static void register_class(lua_State *L, XrayScriptObjectFactory *self, const char *type, const char *clsid, const char *script_clsid)
    {
        int both = resolve_script_userdata(L, type);
        if (both < 0)
        {
            xray_rust_object_factory_missing(self->m_host, type, type);
            return;
        }
        int result = xray_rust_object_factory_add(self->m_host, type, type, clsid, script_clsid, both, both);
        finish_registration(L, result, both, both);
    }

    int script_clsid(const char *clsid) const;

private:
    void *m_host;
};

int XrayScriptObjectFactory::script_clsid(const char *clsid) const
{
    return xray_rust_object_factory_script_clsid(m_host, clsid);
}

struct object_factory_registration_context
{
    lua_State *state;
    void *host;
    XrayScriptObjectFactory *proxy;
};

struct XrayScriptClsid {};

struct script_clsid_registration_context
{
    const char *const *names;
    const int *indices;
    size_t count;
};

int register_script_clsids(lua_State *L)
{
    script_clsid_registration_context *context =
        static_cast<script_clsid_registration_context *>(lua_touserdata(L, 1));
    luabind::class_<XrayScriptClsid> instance("clsid");
    for (size_t index = 0; index < context->count; ++index)
        instance = std::move(instance).enum_("_clsid")[luabind::value(context->names[index], context->indices[index])];
    luabind::module(L)[std::move(instance)];

    lua_newtable(L);
    for (size_t index = 0; index < context->count; ++index)
    {
        lua_pushinteger(L, context->indices[index]);
        lua_setfield(L, -2, context->names[index]);
    }
    lua_setglobal(L, "clsid_table");
    return 0;
}

int get_object_factory(lua_State *L)
{
    XrayScriptObjectFactory *proxy =
        static_cast<XrayScriptObjectFactory *>(lua_touserdata(L, lua_upvalueindex(1)));
    if (!proxy)
        return luaL_error(L, "get_object_factory() is not initialized");
    luabind::object result(L, proxy);
    result.pushvalue();
    return 1;
}

int register_object_factory(lua_State *L)
{
    object_factory_registration_context *context =
        static_cast<object_factory_registration_context *>(lua_touserdata(L, 1));
    lua_newtable(L);
    lua_setfield(L, LUA_REGISTRYINDEX, "xray.factory.creators");
    context->proxy = new XrayScriptObjectFactory(context->host);
    luabind::module(L)
    [
        luabind::class_<XrayScriptObjectFactory>("object_factory")
            .def("register", &XrayScriptObjectFactory::register_classes, luabind::raw<1>())
            .def("register", &XrayScriptObjectFactory::register_class, luabind::raw<1>())
            .def("script_clsid", &XrayScriptObjectFactory::script_clsid)
    ];
    lua_pushlightuserdata(L, context->proxy);
    lua_pushcclosure(L, get_object_factory, 1);
    lua_setglobal(L, "get_object_factory");
    return 0;
}

// The stock `_G.script` creates the four shared basis vectors at top level. These operations
// mirror the corresponding inline Fvector set/add/sub overloads in xrCore/_vector3d.h.
struct XrVec3 { float x, y, z; };
extern "C" XrVec3 xr_vec_normalize_safe(XrVec3, XrVec3);
extern "C" XrVec3 xr_vec_crossproduct(XrVec3, XrVec3, bool, bool);
#define XR_VECTOR_DECL
#include "vector_methods.inc"
#undef XR_VECTOR_DECL

class XrayScriptVector
{
public:
    XrVec3 value() const { return {x, y, z}; }
    XrayScriptVector &assign(XrVec3 v) { return set(v.x, v.y, v.z); }
    XrayScriptVector &normalize_safe() { return normalize_safe(*this); }
    XrayScriptVector &normalize_safe(const XrayScriptVector &v)
    { return assign(xr_vec_normalize_safe(value(), v.value())); }
    XrayScriptVector &crossproduct(const XrayScriptVector &a, const XrayScriptVector &b)
    { return assign(xr_vec_crossproduct(a.value(), b.value(), this == &a, this == &b)); }
#include "vector_methods.inc"
    XrayScriptVector() : x(0.0f), y(0.0f), z(0.0f) {}
    float x, y, z;
    XrayScriptVector &set(float a, float b, float c) { x = a; y = b; z = c; return *this; }
    XrayScriptVector &set(const XrayScriptVector &v) { x = v.x; y = v.y; z = v.z; return *this; }
    XrayScriptVector &add(float s) { x += s; y += s; z += s; return *this; }
    XrayScriptVector &add(float a, float b, float c) { x += a; y += b; z += c; return *this; }
    XrayScriptVector &add(const XrayScriptVector &v) { x += v.x; y += v.y; z += v.z; return *this; }
    XrayScriptVector &add(const XrayScriptVector &a, const XrayScriptVector &b)
    { x = a.x + b.x; y = a.y + b.y; z = a.z + b.z; return *this; }
    XrayScriptVector &sub(float s) { x -= s; y -= s; z -= s; return *this; }
    XrayScriptVector &sub(float a, float b, float c) { x -= a; y -= b; z -= c; return *this; }
    XrayScriptVector &sub(const XrayScriptVector &v) { x -= v.x; y -= v.y; z -= v.z; return *this; }
    XrayScriptVector &sub(const XrayScriptVector &a, const XrayScriptVector &b)
    { x = a.x - b.x; y = a.y - b.y; z = a.z - b.z; return *this; }
};

void console_execute(lua_State *L, XrayScriptConsole *console, const char *command)
{
    if (!console || !command || !xray_rust_console_execute(console->host(), command))
        luaL_error(L, "console command incomplete or unsupported (see host diagnostics): %s",
                   command ? command : "(null)");
}

const char *console_get_string(XrayScriptConsole *console, const char *command)
{
    return console ? xray_rust_console_get_string(console->host(), command) : nullptr;
}

bool console_get_bool(XrayScriptConsole *console, const char *command)
{
    const char *value = console_get_string(console, command);
    return value && (std::strcmp(value, "on") == 0 || std::strcmp(value, "true") == 0 || std::strcmp(value, "1") == 0);
}

float console_get_float(lua_State *L, XrayScriptConsole *console, const char *command)
{
    float value = 0.0f;
    if (!console || !command || !xray_rust_console_get_float(console->host(), command, &value))
        luaL_error(L, "unsupported console float: %s", command ? command : "(null)");
    return value;
}

struct console_registration_context
{
    void *host;
    XrayScriptConsole *proxy;
};

int get_console(lua_State *L)
{
    XrayScriptConsole *proxy = static_cast<XrayScriptConsole *>(lua_touserdata(L, lua_upvalueindex(1)));
    if (!proxy)
        return luaL_error(L, "get_console() is not initialized");
    luabind::object result(L, proxy);
    result.pushvalue();
    return 1;
}

int register_console(lua_State *L)
{
    console_registration_context *context =
        static_cast<console_registration_context *>(lua_touserdata(L, 1));
    context->proxy = new XrayScriptConsole(context->host);
    luabind::module(L)
    [
        luabind::class_<XrayScriptConsole>("CConsole")
            .def("execute", &console_execute, luabind::raw<1>())
            .def("get_float", &console_get_float, luabind::raw<1>())
            .def("get_string", &console_get_string)
            .def("get_token", &console_get_string)
            .def("get_bool", &console_get_bool)
    ];
    lua_pushlightuserdata(L, context->proxy);
    lua_pushcclosure(L, get_console, 1);
    lua_setglobal(L, "get_console");
    return 0;
}

extern "C" int xray_rust_delete_save_file(void *, const char *);
extern "C" int xray_rust_list_save_files(
    void *, const char *, int (*)(void *, const char *, uint64_t), void *);

enum SaveFileListConstant {
    ListFiles = 1 << 0,
    RootOnly = 1 << 3,
    SortByModifiedDescending = 5,
};

struct ScriptSaveFile {
    std::string name;
    uint64_t modified;

    const char *name_full() const { return name.c_str(); }

    const char *modification_date() {
        const auto seconds = static_cast<std::time_t>(modified / 1000000000);
        const auto *local = std::localtime(&seconds);
        if (!local || !std::strftime(date.data(), date.size(), "%d/%m/%Y %H:%M", local))
            date[0] = 0;
        return date.data();
    }

    std::array<char, 32> date{};
};

struct ScriptSaveFileList {
    std::vector<ScriptSaveFile> entries;

    unsigned size() const { return static_cast<unsigned>(entries.size()); }

    static luabind::object get_at(lua_State *L, const ScriptSaveFileList *self, unsigned index) {
        if (index < self->entries.size()) {
            return luabind::object(L, self->entries[index]);
        }
        lua_pushnil(L);
        luabind::object result(L);
        result.set();
        return result;
    }

    void sort(unsigned mode) {
        if (mode == SortByModifiedDescending) {
            std::stable_sort(entries.begin(), entries.end(), [](const ScriptSaveFile &first,
                    const ScriptSaveFile &second) { return first.modified > second.modified; });
        }
    }

    static int append(void *context, const char *name, uint64_t modified) noexcept {
        try {
            static_cast<ScriptSaveFileList *>(context)->entries.push_back({name, modified});
            return 1;
        } catch (...) {
            return 0;
        }
    }
};

struct ScriptFS {
    ScriptSaveFileList list_saves(const char *alias, unsigned flags, const char *mask) const {
        ScriptSaveFileList files;
        if (std::strcmp(alias, "$game_saves$") == 0 && flags == (ListFiles | RootOnly)) {
            if (!xray_rust_list_save_files(host, mask, &ScriptSaveFileList::append, &files)) {
                files.entries.clear();
            }
        }
        return files;
    }
    static void file_delete(lua_State *L, const ScriptFS *self, const char *alias, const char *name) {
        if (std::strcmp(alias, "$game_saves$") != 0 || !xray_rust_delete_save_file(self->host, name)) {
            luaL_error(L, "could not delete saved game file: %s", name);
        }
    }

    void *host;
    const char *update_path(const char *alias, const char *suffix) const {
        return xray_rust_update_path(host, alias, suffix);
    }
    bool path_exist(const char *alias) const { return update_path(alias, "") != NULL; }
};

class XrayScriptIni
{
public:
    XrayScriptIni(lua_State *state, void *view) : m_state(state), m_host(view), owned(false) {}
    XrayScriptIni(const luabind::object &path) : m_state(path.lua_state()), m_host(NULL), owned(true)
    {
        lua_pushlightuserdata(m_state, &luabind_host_registry_key);
        lua_rawget(m_state, LUA_REGISTRYINDEX);
        void *host = lua_touserdata(m_state, -1);
        lua_pop(m_state, 1);
        path.pushvalue();
        if (lua_istable(m_state, -1)) {
            lua_getfield(m_state, -1, "custom_data");
            m_host = xray_rust_spawn_ini(luaL_checkstring(m_state, -1));
            lua_pop(m_state, 2);
            if (!m_host) luaL_error(m_state, "invalid spawn INI");
            autosave = false;
            return;
        }
        const char *name = lua_type(m_state, -1) == LUA_TSTRING ? lua_tostring(m_state, -1) : NULL;
        if (name) m_host = xray_rust_ini_open(host, name);
        if (!m_host) luaL_error(m_state, "cannot open $game_config$%s", name ? name : "<expected file name>");
        lua_pop(m_state, 1);
        m_host_userdata = host;
    }
    ~XrayScriptIni() {
        if (owned && m_host) {
            // Use drop_with_save to honor save_at_end flag (C++ CInifile behavior)
            xray_rust_ini_drop_with_save(m_host_userdata, m_host);
        }
    }

    void set_readonly(bool b) {
        readonly = b;
        if (owned && m_host) xray_rust_ini_set_read_only(m_host, b ? 1 : 0);
    }
    void set_override_names(bool b) { replace = b; }
    void save_at_end(bool b) {
        autosave = b;
        if (owned && m_host) xray_rust_ini_set_save_at_end(m_host, b ? 1 : 0);
    }
    bool write_memory(const char *section, const char *key, const char *value) {
        return owned && !readonly &&
            xray_rust_ini_write(m_host, section, key, value, replace);
    }

    static bool save_as(lua_State *L, XrayScriptIni *ini, const char *path) {
        if (!path) {
            luaL_error(L, "File name is null");
            return false;
        }
        lua_pushlightuserdata(L, &luabind_host_registry_key);
        lua_rawget(L, LUA_REGISTRYINDEX);
        void *host = lua_touserdata(L, -1);
        lua_pop(L, 1);
        return xray_rust_ini_save_as(host, ini->m_host, path) != 0;
    }

    bool r_line(const char *section, int index, luabind::internal_string &key, luabind::internal_string &value) const
    {
        const char *name = xray_rust_ini_key(m_host, section, index);
        if (!name) return false;
        key = name;
        value = r_string(section, name);
        return true;
    }

    bool section_exist(const char *section) const
    {
        return xray_rust_ini_section_exists(m_host, section) != 0;
    }

    bool line_exist(const char *section, const char *line) const
    {
        return xray_rust_ini_line_exists(m_host, section, line) != 0;
    }

    const char *r_string(const char *section, const char *line) const
    {
        const char *value = xray_rust_ini_value(m_host, section, line);
        return value ? value : "";
    }

    int r_s32(const char *section, const char *line) const
    {
        return std::atoi(r_string(section, line));
    }

    unsigned int r_u32(const char *section, const char *line) const
    {
        return static_cast<unsigned int>(std::strtoul(r_string(section, line), NULL, 10));
    }

    float r_float(const char *section, const char *line) const
    {
        return static_cast<float>(std::atof(r_string(section, line)));
    }

    bool r_bool(const char *section, const char *line) const
    {
        const char *value = r_string(section, line);
        char lowered[8] = {};
        size_t length = std::strlen(value);
        if (length >= sizeof(lowered))
            return false;
        for (size_t i = 0; i < length; ++i)
            lowered[i] = static_cast<char>(std::tolower(static_cast<unsigned char>(value[i])));
        return std::strcmp(lowered, "true") == 0 || std::strcmp(lowered, "1") == 0 ||
               std::strcmp(lowered, "yes") == 0 || std::strcmp(lowered, "on") == 0;
    }

    unsigned int line_count(const char *section) const
    {
        return static_cast<unsigned int>(xray_rust_ini_line_count(m_host, section));
    }

    void section_for_each(const luabind::object &callback) const
    {
        const size_t count = xray_rust_ini_section_count(m_host);
        for (size_t i = 0; i < count; ++i)
        {
            const char *section = xray_rust_ini_section_at(m_host, i);
            if (!section)
                continue;
            luabind::object result = callback(section);
            if (result.is_valid() && luabind::object_cast<bool>(result))
                return;
        }
    }

private:
    lua_State *m_state;
    void *m_host;
    void *m_host_userdata = nullptr;  // Store host for drop_with_save
    bool owned;
    bool readonly = true, replace = false, autosave = true;
};

struct ini_registration_context
{
    void *host;
    XrayScriptIni *proxy;
};

int system_ini(lua_State *L)
{
    XrayScriptIni *proxy = static_cast<XrayScriptIni *>(lua_touserdata(L, lua_upvalueindex(1)));
    if (!proxy)
        return luaL_error(L, "system_ini() is not initialized");
    luabind::object result(L, proxy);
    result.pushvalue();
    return 1;
}

int register_ini(lua_State *L)
{
    ini_registration_context *context = static_cast<ini_registration_context *>(lua_touserdata(L, 1));
    context->proxy = new XrayScriptIni(L, context->host);

    luabind::module(L)
    [
        luabind::class_<XrayScriptIni>("ini_file")
            .def("set_readonly", &XrayScriptIni::set_readonly)
            .def("set_override_names", &XrayScriptIni::set_override_names)
            .def("save_at_end", &XrayScriptIni::save_at_end)
            .def("w_string", &XrayScriptIni::write_memory)
            .def("save_as", &XrayScriptIni::save_as, luabind::raw<1>())
            .def(luabind::constructor<const luabind::object &>())
            .def("r_line", &XrayScriptIni::r_line, luabind::out_value<4>() + luabind::out_value<5>())
            .def("section_exist", &XrayScriptIni::section_exist)
            .def("line_exist", &XrayScriptIni::line_exist)
            .def("r_string", &XrayScriptIni::r_string)
            .def("r_s32", &XrayScriptIni::r_s32)
            .def("r_u32", &XrayScriptIni::r_u32)
            .def("r_float", &XrayScriptIni::r_float)
            .def("r_bool", &XrayScriptIni::r_bool)
            .def("line_count", &XrayScriptIni::line_count)
            .def("section_for_each", &XrayScriptIni::section_for_each)
    ];

    lua_pushlightuserdata(L, context->proxy);
    lua_pushcclosure(L, system_ini, 1);
    lua_setglobal(L, "system_ini");
    return 0;
}

const char *translate_string_lua(lua_State *L, const char *str)
{
    lua_pushlightuserdata(L, &luabind_host_registry_key);
    lua_rawget(L, LUA_REGISTRYINDEX);
    void *host = lua_touserdata(L, -1);
    lua_pop(L, 1);
    return xray_rust_translate_string(host, str ? str : "");
}

int register_game_time(lua_State *L)
{
    using namespace luabind;
    module(L, "game")
    [
        def("translate_string", &translate_string_lua, raw<1>()),
        class_<XrayScriptTime>("CTime")
            .enum_("date_format")
            [
                value("DateToDay", 0),
                value("DateToMonth", 1),
                value("DateToYear", 2)
            ]
            .enum_("time_format")
            [
                value("TimeToHours", 0),
                value("TimeToMinutes", 1),
                value("TimeToSeconds", 2),
                value("TimeToMilisecs", 3)
            ]
            .def(constructor<>())
            .def(constructor<const XrayScriptTime &>())
            .def(const_self < XrayScriptTime())
            .def(const_self <= XrayScriptTime())
            .def(const_self > XrayScriptTime())
            .def(const_self >= XrayScriptTime())
            .def(const_self == XrayScriptTime())
            .def(self + XrayScriptTime())
            .def(self - XrayScriptTime())
            .def("diffSec", &XrayScriptTime::diffSec)
            .def("add", &XrayScriptTime::add)
            .def("sub", &XrayScriptTime::sub)
            .def("setHMS", &XrayScriptTime::setHMS)
            .def("setHMSms", &XrayScriptTime::setHMSms)
            .def("set", &XrayScriptTime::set)
            .def("get", &XrayScriptTime::get,
                 out_value<2>() + out_value<3>() + out_value<4>() + out_value<5>() +
                     out_value<6>() + out_value<7>() + out_value<8>())
    ];
    return 0;
}

struct Point2 {
    float x=0, y=0;
    Point2& set(float a,float b) { x=a; y=b; return *this; }
};
struct Rect {
    float x1=0,y1=0,x2=0,y2=0;
    Rect& set(float a,float b,float c,float d) { x1=a; y1=b; x2=c; y2=d; return *this; }
};

struct FactoryClient {
    virtual ~FactoryClient() = default;
    virtual FactoryClient* construct() { return this; }
};
struct Window {
    virtual ~Window() = default;
    Point2 position, size;
    bool enabled=true, shown=true, hide_lock=false, auto_delete=false;
    void show(bool on) { if (!hide_lock || !on) enabled=shown=on; }
    void lock(bool on) { hide_lock=on; if(on) show(false); }
    void enable(bool on) { enabled=on; }
    bool is_enabled() const { return enabled; }
    bool is_shown() const { return shown; }
    bool locked() const { return hide_lock; }
    void set_auto(bool on) { auto_delete=on; }
    bool is_auto() const { return auto_delete; }
    void set_rect(const Rect& r) { position.set(r.x1,r.y1); size.set(r.x2-r.x1,r.y2-r.y1); }
    void set_pos(const Point2& p) { position=p; }
    void set_size(const Point2& p) { size=p; }
    Point2 get_pos() const { return position; }
    float width() const { return size.x; }
    float height() const { return size.y; }
};
struct StaticWidget : Window {};
struct ButtonWidget : StaticWidget {};
struct ThreeTextureButtonWidget : ButtonWidget {};
struct CheckButtonWidget : ThreeTextureButtonWidget {};
struct EditBoxWidget : StaticWidget {};
struct ComboBoxWidget : Window {};
struct TextWidget : Window {};
struct FrameWidget : Window {};
struct ProgressBarWidget : Window {};
struct ScrollViewWidget : Window {};
struct FrameLineWidget : Window {};
struct ListBoxItemWidget : Window {
    ListBoxItemWidget() = default;
    explicit ListBoxItemWidget(float height) { size.y = height; }
};
struct ListBoxWidget : ScrollViewWidget {};
struct MMShniagaWidget : Window {};

template <typename T>
T *ui_window_cast(Window *w)
{
    return dynamic_cast<T *>(w);
}

struct UiEventsEnum {};

struct Dialog : Window {
    Dialog() { shown=false; }
};
struct MessageBoxEx : Dialog {};
struct ScriptDialog : Dialog, FactoryClient {
    // The reference CUIDialogWndEx defaults. Lua subclasses override these hooks.
    bool dispatch(int,int) { return true; }
    bool load(const char*) { return true; }
};

// Same VM-owned host as the FS proxy. Read fields on demand so retained
// device() references observe the next resize and frame.
struct ScriptDevice {
    void *host;
    unsigned width() const { return xray_rust_device_value(host, 0); }
    unsigned height() const { return xray_rust_device_value(host, 1); }
    unsigned frame() const { return xray_rust_device_value(host, 2); }
    bool paused() const { return xray_rust_device_value(host, 3) != 0; }
    void set_paused(bool paused) { xray_rust_device_set_paused(host, paused ? 1 : 0); }
    unsigned continual() const { return xray_rust_device_value(host, 4); }
    unsigned global() const { return xray_rust_time_global(host); }
};

void push_retained_server_object(lua_State *L, int id) {
    lua_getfield(L, LUA_REGISTRYINDEX, "xray.engine.server_objects");
    if (id >= 0 && id < 0xffff && lua_istable(L, -1))
        lua_rawgeti(L, -1, id);
    else
        lua_pushnil(L);
    lua_remove(L, -2);
}

struct ScriptAlifeSimulator {
    void *host;
    static luabind::object level_name(lua_State *L, ScriptAlifeSimulator *, int id) {
        lua_getfield(L, LUA_REGISTRYINDEX, "xray.alife.level_names");
        if (lua_istable(L, -1))
            lua_rawgeti(L, -1, id);
        else
            lua_pushnil(L);
        lua_remove(L, -2);
        luabind::object result(L);
        result.set();
        return result;
    }
    static luabind::object object(lua_State *L, ScriptAlifeSimulator *, int id) {
        push_retained_server_object(L, id);
        luabind::object result(L);
        result.set();
        return result;
    }
    static luabind::object create(lua_State *L, ScriptAlifeSimulator *, const char *section,
                                   const XrayScriptVector &position, uint32_t node, uint16_t graph) {
        lua_getfield(L, LUA_REGISTRYINDEX, "xray.engine.create_squad");
        lua_pushstring(L, section);
        lua_pushnumber(L, position.x);
        lua_pushnumber(L, position.y);
        lua_pushnumber(L, position.z);
        lua_pushnumber(L, node);
        lua_pushinteger(L, graph);
        if (lua_pcall(L, 6, 1, 0) != 0)
            lua_error(L);
        luabind::object result(L);
        result.set();
        return result;
    }

    static luabind::object create_with_parent(lua_State *L, ScriptAlifeSimulator *self, const char *section,
                                              const XrayScriptVector &position, uint32_t node, uint16_t graph,
                                              uint16_t parent) {
        if (parent == 0xffff)
            return create(L, self, section, position, node, graph);
        // Squad entities are world objects and cannot attach to an inventory owner.
        lua_pushnil(L);
        luabind::object result(L);
        result.set();
        return result;
    }

    static luabind::object create_with_registration(lua_State *L, ScriptAlifeSimulator *self, const char *section,
                                                    const XrayScriptVector &position, uint32_t node, uint16_t graph,
                                                    uint16_t parent, bool) {
        // The native overload registers a spawn without a parent even when reg is false.
        return create_with_parent(L, self, section, position, node, graph, parent);
    }

    static bool has_info(lua_State *L, ScriptAlifeSimulator *, int id, const char *name) {
        lua_getfield(L, LUA_REGISTRYINDEX, "xray.alife.info");
        bool found = false;
        if (lua_istable(L, -1)) {
            lua_rawgeti(L, -1, id);
            if (lua_istable(L, -1)) {
                lua_getfield(L, -1, name);
                found = lua_toboolean(L, -1) != 0;
                lua_pop(L, 1);
            }
            lua_pop(L, 1);
        }
        lua_pop(L, 1);
        return found;
    }
    static bool valid_id(ScriptAlifeSimulator *, int id) {
        return id >= 0 && id < 65535;
    }
};

struct ScriptMainMenu {
    void *host;
    static const char *player_name(lua_State *L, ScriptMainMenu *self) {
        const char *name = xray_rust_main_menu_player_name(self->host);
        if (!name) luaL_error(L, "main menu controller is no longer available");
        return name;
    }
};

extern "C" const char *xray_rust_saved_game_info(void *, const char *, float *, uint32_t *);

static int saved_game_info(lua_State *L) {
    void *host = lua_touserdata(L, lua_upvalueindex(1));
    float health;
    uint32_t date[7];
    const char *level = xray_rust_saved_game_info(host, luaL_checkstring(L, 1), &health, date);
    if (!level) return 0;
    lua_pushstring(L, level);
    lua_pushnumber(L, health);
    for (auto part : date) lua_pushinteger(L, part);
    return 9;
}

int register_fs_base(lua_State *L)
{
    using namespace luabind;
    module(L)[
        def("bit_or", +[](int first, int second) { return first | second; }),
        class_<ScriptSaveFile>("FS_item")
            .def("NameFull", &ScriptSaveFile::name_full)
            .def("ModifDigitOnly", &ScriptSaveFile::modification_date),
        class_<ScriptSaveFileList>("FS_file_list_ex")
            .def("Size", &ScriptSaveFileList::size)
            .def("GetAt", &ScriptSaveFileList::get_at, raw<1>())
            .def("Sort", &ScriptSaveFileList::sort),
        luabind::class_<ScriptFS>("FS")
            .enum_("FS_List")[value("FS_ListFiles", ListFiles), value("FS_RootOnly", RootOnly)]
            .enum_("FS_sort_mode")[value("FS_sort_by_modif_down", SortByModifiedDescending)]
            .def("path_exist", &ScriptFS::path_exist)
            .def("update_path", &ScriptFS::update_path)
            .def("file_list_open_ex", &ScriptFS::list_saves)
            .def("file_delete", &ScriptFS::file_delete, raw<1>()),
        class_<FactoryClient>("DLL_Pure")
            .def(constructor<>())
            .def("_construct",&FactoryClient::construct,return_reference_to<1>())
    ];
    lua_pushlightuserdata(L, &luabind_host_registry_key);
    lua_rawget(L, LUA_REGISTRYINDEX);
    ScriptFS fs = { lua_touserdata(L, -1) };
    lua_pop(L, 1);
    luabind::object locator(L, fs);
    locator.pushvalue();
    lua_pushcclosure(L, [](lua_State *state) {
        lua_pushvalue(state, lua_upvalueindex(1));
        return 1;
    }, 1);
    lua_setglobal(L, "getFS");
    lua_pushlightuserdata(L, fs.host);
    lua_pushcclosure(L, saved_game_info, 1);
    lua_setglobal(L, "xray_saved_game_info");
    return 0;
}

extern "C" int xray_lua_register_fs_base(lua_State *L) {
    return lua_cpcall(L, register_fs_base, NULL);
}

// CScriptXmlInit owns its document. The Rust XML reader also owns the local
// root and returned strings, so Lua never sees pointers to XML nodes.
class ScriptXml {
    void *view = nullptr;
public:
    ScriptXml() = default;
    ScriptXml(const ScriptXml &) = delete;
    ScriptXml &operator=(const ScriptXml &) = delete;
    ~ScriptXml() { xray_rust_xml_drop(view); }

    static void parse_dir(lua_State *L, ScriptXml *self, const char *dir, const char *file) {
        lua_pushlightuserdata(L, &luabind_host_registry_key);
        lua_rawget(L, LUA_REGISTRYINDEX);
        void *host = lua_touserdata(L, -1);
        lua_pop(L, 1);
        void *next = xray_rust_xml_open(host, dir, file);
        if (!next) {
            luaL_error(L, "XML load failed: %s/%s", dir, file);
            return;
        }
        xray_rust_xml_drop(self->view);
        self->view = next;
    }
    static void parse(lua_State *L, ScriptXml *self, const char *file) {
        parse_dir(L, self, "ui", file);
    }
    bool exists(const char *path, int index) const {
        return xray_rust_xml_node(view, path, index, 0) != 0;
    }
    bool navigate(const char *path, int index) {
        return xray_rust_xml_node(view, path, index, 1) != 0;
    }
    void reset() { xray_rust_xml_node(view, nullptr, 0, 1); }
    void leave_node() { xray_rust_xml_node(view, nullptr, 0, 2); }
    int count(const char *path, int index, const char *tag) const {
        return xray_rust_xml_count(view, path, index, tag);
    }
    const char *read(const char *path, int index) const {
        return xray_rust_xml_read(view, path, index, nullptr);
    }
    const char *attribute(const char *path, int index, const char *name) const {
        return xray_rust_xml_read(view, path, index, name);
    }
};

int lookup_level_object(lua_State *L);

int register_ui(lua_State *L)
{
    using namespace luabind;
    module(L)[
        class_<ScriptMainMenu>("CMainMenu")
            .def("GetPlayerName", &ScriptMainMenu::player_name, raw<1>()),
        class_<ScriptDevice>("render_device")
            .property("width", &ScriptDevice::width)
            .property("height", &ScriptDevice::height)
            .property("frame", &ScriptDevice::frame)
            .def("is_paused", &ScriptDevice::paused)
            .def("pause", &ScriptDevice::set_paused)
            .def("time_global", &ScriptDevice::global)
            .def("time_continual", &ScriptDevice::continual),
        class_<ScriptAlifeSimulator>("CALifeSimulator")
            .def("object", &ScriptAlifeSimulator::object, raw<1>())
            .def("level_name", &ScriptAlifeSimulator::level_name, raw<1>())
            .def("create", &ScriptAlifeSimulator::create, raw<1>())
            .def("create", &ScriptAlifeSimulator::create_with_parent, raw<1>())
            .def("create", &ScriptAlifeSimulator::create_with_registration, raw<1>())
            .def("has_info", &ScriptAlifeSimulator::has_info, raw<1>())
            .def("valid_id", &ScriptAlifeSimulator::valid_id),
        class_<Window>("CUIWindow")
            .def(constructor<>())
            .def("Enable",&Window::enable).def("IsEnabled",&Window::is_enabled)
            .def("Show",&Window::show).def("IsShown",&Window::is_shown)
            .def("SetHideLock",&Window::lock).def("GetHideLock",&Window::locked)
            .def("SetAutoDelete",&Window::set_auto).def("IsAutoDelete",&Window::is_auto)
            .def("SetWndRect",&Window::set_rect).def("SetWndPos",&Window::set_pos)
            .def("SetWndSize",&Window::set_size).def("GetWndPos",&Window::get_pos)
            .def("GetWidth",&Window::width).def("GetHeight",&Window::height)
            .def("cast_Static",&ui_window_cast<StaticWidget>)
            .def("cast_3tButton",&ui_window_cast<ThreeTextureButtonWidget>)
            .def("cast_TextWnd",&ui_window_cast<TextWidget>)
            .def("cast_FrameWindow",&ui_window_cast<FrameWidget>)
            .def("cast_ScrollView",&ui_window_cast<ScrollViewWidget>)
            .def("cast_MMShniaga",&ui_window_cast<MMShniagaWidget>),
        class_<StaticWidget, Window>("CUIStatic").def(constructor<>()),
        class_<ButtonWidget, StaticWidget>("CUIButton").def(constructor<>()),
        class_<ThreeTextureButtonWidget, ButtonWidget>("CUI3tButton").def(constructor<>()),
        class_<EditBoxWidget, StaticWidget>("CUIEditBox").def(constructor<>()),
        class_<ComboBoxWidget, Window>("CUIComboBox").def(constructor<>()),
        class_<TextWidget, Window>("CUITextWnd").def(constructor<>()),
        class_<FrameWidget, Window>("CUIFrameWindow").def(constructor<>()),
        class_<FrameLineWidget, Window>("CUIFrameLineWnd").def(constructor<>()),
        class_<ProgressBarWidget, Window>("CUIProgressBar").def(constructor<>()),
        class_<ScrollViewWidget, Window>("CUIScrollView").def(constructor<>()),
        class_<ListBoxItemWidget, Window>("CUIListBoxItem")
            .def(constructor<>()).def(constructor<float>()),
        class_<ListBoxWidget, ScrollViewWidget>("CUIListBox").def(constructor<>()),
        class_<MMShniagaWidget, Window>("CUIMMShniaga")
            .def(constructor<>())
            .enum_("enum_page_id")
            [
                value("epi_main", 0),
                value("epi_new_game", 1),
                value("epi_new_network_game", 2)
            ],
        class_<UiEventsEnum>("ui_events")
            .enum_("events")
            [
                value("WINDOW_LBUTTON_DOWN", 0),
                value("WINDOW_RBUTTON_DOWN", 1),
                value("WINDOW_LBUTTON_UP", 3),
                value("WINDOW_RBUTTON_UP", 4),
                value("WINDOW_MOUSE_MOVE", 6),
                value("WINDOW_MOUSE_WHEEL_UP", 7),
                value("WINDOW_MOUSE_WHEEL_DOWN", 8),
                value("WINDOW_LBUTTON_DB_CLICK", 9),
                value("WINDOW_KEY_PRESSED", 10),
                value("WINDOW_KEY_RELEASED", 11),
                value("WINDOW_KEYBOARD_CAPTURE_LOST", 14),
                value("BUTTON_CLICKED", 17),
                value("BUTTON_DOWN", 18),
                value("TAB_CHANGED", 19),
                value("CHECK_BUTTON_SET", 20),
                value("CHECK_BUTTON_RESET", 21),
                value("RADIOBUTTON_SET", 22),
                value("SCROLLBOX_MOVE", 30),
                value("SCROLLBAR_VSCROLL", 31),
                value("SCROLLBAR_HSCROLL", 32),
                value("LIST_ITEM_CLICKED", 35),
                value("LIST_ITEM_SELECT", 36),
                value("PROPERTY_CLICKED", 38),
                value("MESSAGE_BOX_OK_CLICKED", 39),
                value("MESSAGE_BOX_YES_CLICKED", 40),
                value("MESSAGE_BOX_QUIT_WIN_CLICKED", 41),
                value("MESSAGE_BOX_QUIT_GAME_CLICKED", 42),
                value("MESSAGE_BOX_NO_CLICKED", 43),
                value("MESSAGE_BOX_CANCEL_CLICKED", 44),
                value("MESSAGE_BOX_COPY_CLICKED", 45),
                value("EDIT_TEXT_COMMIT", 82),
                value("MAIN_MENU_RELOADED", 87)
            ],
        class_<CheckButtonWidget, ThreeTextureButtonWidget>("CUICheckButton").def(constructor<>()),
        class_<Dialog, Window>("CUIDialogWnd")
            .def("_SetDialogShown", &Window::show),
        class_<MessageBoxEx, Dialog>("CUIMessageBoxEx").def(constructor<>()),
        class_<ScriptDialog, bases<Dialog, FactoryClient>>("CUIScriptWnd")
            .def(constructor<>())
            .def("Dispatch",&ScriptDialog::dispatch)
            .def("Load",&ScriptDialog::load),
        class_<ScriptXml>("CScriptXmlInit")
            .def(constructor<>())
            .def("ParseFile", &ScriptXml::parse, raw<1>())
            .def("ParseDirFile", &ScriptXml::parse_dir, raw<1>())
            .def("NodeExist", &ScriptXml::exists)
            .def("GetNodesNum", &ScriptXml::count)
            .def("NavigateToNode", &ScriptXml::navigate)
            .def("NavigateToRoot", &ScriptXml::reset)
            .def("_leave_node", &ScriptXml::leave_node)
            .def("ReadAttribute", &ScriptXml::attribute)
            .def("ReadValue", &ScriptXml::read)
    ];
    lua_pushlightuserdata(L, &luabind_host_registry_key);
    lua_rawget(L, LUA_REGISTRYINDEX);
    ScriptDevice device = { lua_touserdata(L, -1) };
    lua_pop(L, 1);
    lua_getglobal(L, "level");
    if (lua_isnil(L, -1)) {
        lua_pop(L, 1);
        lua_newtable(L);
    }
    lua_pushlightuserdata(L, device.host);
    lua_pushcclosure(L, [](lua_State *state) {
        lua_pushboolean(state, xray_rust_level_present(lua_touserdata(state, lua_upvalueindex(1))));
        return 1;
    }, 1);
    lua_setfield(L, -2, "present");
    lua_pushcfunction(L, lookup_level_object);
    lua_setfield(L, -2, "object_by_id");
    lua_setglobal(L, "level");
    lua_newtable(L);
    lua_pushlightuserdata(L, device.host);
    luabind::object menu_proxy(L, ScriptMainMenu{device.host});
    menu_proxy.pushvalue();
    lua_pushcclosure(L, [](lua_State *state) {
        if (xray_rust_main_menu_available(lua_touserdata(state, lua_upvalueindex(1))))
            lua_pushvalue(state, lua_upvalueindex(2));
        else
            lua_pushnil(state);
        return 1;
    }, 2);
    lua_setfield(L, -2, "get_main_menu");
    lua_setglobal(L, "main_menu");
    lua_pushlightuserdata(L, device.host);
    lua_pushcclosure(L, [](lua_State *state) {
        int code = static_cast<int>(luaL_checkinteger(state, 1));
        lua_pushinteger(state, xray_rust_dik_to_bind(lua_touserdata(state, lua_upvalueindex(1)), code));
        return 1;
    }, 1);
    lua_setglobal(L, "dik_to_bind");
    lua_pushlightuserdata(L, device.host);
    lua_pushcclosure(L, [](lua_State *state) {
        int action = static_cast<int>(luaL_checkinteger(state, 1));
        int slot = static_cast<int>(luaL_optinteger(state, 2, -1));
        lua_pushinteger(state, xray_rust_bind_to_dik(lua_touserdata(state, lua_upvalueindex(1)), action, slot));
        return 1;
    }, 1);
    lua_setglobal(L, "bind_to_dik");
    lua_pushlightuserdata(L, device.host);
    lua_pushcclosure(L, [](lua_State *state) {
        const int operation = static_cast<int>(luaL_checkinteger(state, 1));
        const char *action = luaL_optstring(state, 2, "");
        const int slot = static_cast<int>(luaL_optinteger(state, 3, 0));
        const int code = static_cast<int>(luaL_optinteger(state, 4, 0));
        lua_pushinteger(state, xray_rust_binding_edit(
            lua_touserdata(state, lua_upvalueindex(1)), operation, action, slot, code));
        return 1;
    }, 1);
    lua_setglobal(L, "xray_binding_edit");
    luabind::object proxy(L, device);
    proxy.pushvalue();
    lua_pushcclosure(L, [](lua_State *state) {
        lua_pushvalue(state, lua_upvalueindex(1));
        return 1;
    }, 1);
    lua_setglobal(L, "device");
    lua_newtable(L);
    lua_pushlightuserdata(L, device.host);
    lua_pushcclosure(L, [](lua_State *state) {
        ScriptSquadRegistration result{};
        const char *section = luaL_checkstring(state, 1);
        const float x = static_cast<float>(luaL_checknumber(state, 2));
        const float y = static_cast<float>(luaL_checknumber(state, 3));
        const float z = static_cast<float>(luaL_checknumber(state, 4));
        const uint32_t node = static_cast<uint32_t>(luaL_checknumber(state, 5));
        const uint16_t graph = static_cast<uint16_t>(luaL_checkinteger(state, 6));
        if (!xray_rust_create_script_squad(lua_touserdata(state, lua_upvalueindex(1)),
                                           section, x, y, z, node, graph, &result))
            return 0;
        lua_pushinteger(state, result.id);
        lua_pushinteger(state, result.creator);
        lua_pushinteger(state, result.script_clsid);
        return 3;
    }, 1);
    lua_setfield(L, -2, "create");
    lua_pushlightuserdata(L, device.host);
    lua_pushcclosure(L, [](lua_State *state) {
        const auto id = luaL_checkinteger(state, 1);
        if (id >= 0 && id < 0xffff)
            xray_rust_finish_script_squad(lua_touserdata(state, lua_upvalueindex(1)), static_cast<uint16_t>(id), lua_toboolean(state, 2));
        return 0;
    }, 1);
    lua_setfield(L, -2, "finish");
    lua_setfield(L, LUA_REGISTRYINDEX, "xray.engine.squad_host");
    lua_pushlightuserdata(L, device.host);
    luabind::object alife_proxy(L, ScriptAlifeSimulator{device.host});
    alife_proxy.pushvalue();
    lua_pushcclosure(L, [](lua_State *state) {
        if (xray_rust_alife_active(lua_touserdata(state, lua_upvalueindex(1))))
            lua_pushvalue(state, lua_upvalueindex(2));
        else
            lua_pushnil(state);
        return 1;
    }, 2);
    lua_setglobal(L, "alife");
    return 0;
}

extern "C" int xray_lua_register_ui(lua_State *L) {
    return lua_cpcall(L, register_ui, NULL);
}

// ============================================================================
// Native Client & Server Entity Hierarchy (mirrors xrGame & xrServerEntities)
// ============================================================================

struct ScriptSheduled {
    virtual ~ScriptSheduled() = default;
};
struct ScriptCollidable {
    virtual ~ScriptCollidable() = default;
};
struct ScriptRenderable {
    virtual ~ScriptRenderable() = default;
};

struct ScriptRotation {
    float pitch = 0.0f;
    float yaw = 0.0f;
    float roll = 0.0f;
};

// Client CGameObject mirroring src/xrGame/GameObject.h
static void copy_cstr(char *dst, size_t cap, const char *src);
struct WeaponUpgradeSet {
    std::set<std::string> ids;
    void add(const char *id) { if (id && *id) ids.insert(id); }
    bool has(const char *id) const { return id && ids.count(id); }
};
struct ScriptGameObjectBase : FactoryClient, ScriptSheduled, ScriptCollidable, ScriptRenderable {
    uint16_t m_id = 0xffff;
    uint16_t m_parent_id = 0xffff;
    int m_script_clsid = -1;
    bool m_spawned = false;
    bool m_enabled = false;
    char m_section[128] = {};
    char m_name[128] = {};
    char m_visual[256] = {};
    XrayScriptVector m_position;
    XrayScriptVector m_angle;
    uint32_t m_level_vertex = UINT32_MAX;
    uint16_t m_game_vertex = UINT16_MAX;
    static uint32_t game_vertex(lua_State *L, ScriptGameObjectBase *self) {
        if (!self->live) luaL_error(L, "game_vertex_id on retired level object");
        return self->m_game_vertex;
    }
    bool live = false;
    bool world_client = false;
    void retire() { live = false; m_spawned = false; }
    static XrayScriptVector position(lua_State *L, ScriptGameObjectBase *self) {
        if (!self->live) luaL_error(L, "position on retired level object");
        return self->m_position;
    }
    static uint32_t level_vertex(lua_State *L, ScriptGameObjectBase *self) {
        if (!self->live) luaL_error(L, "level_vertex_id on retired level object");
        return self->m_level_vertex;
    }
    uint16_t id() const { return m_id; }

    uint16_t ammo_elapsed = 0, capacity = 0;
    int ammo_type = 0, addon_flags = 0;
    WeaponUpgradeSet upgrades;
    int mode = 0, grenade_feed = 0;
    bool jammed = false, grenade_mode = false;
    bool weapon_in_grenade_mode() const { return grenade_mode; }
    bool is_misfire() const { return jammed; }
    int get_ammo_in_magazine() const { return grenade_mode ? (grenade_feed & 63) : ammo_elapsed; }
    void set_operation(int index, bool jam, bool launcher, int feed) {
        mode = index; jammed = jam; grenade_mode = launcher; grenade_feed = feed;
        upgrades.ids.clear();
    }
    void mirror_upgrade(const char *id) { upgrades.add(id); }
    bool has_upgrade(const char *id) const { return upgrades.has(id); }
    static bool change(lua_State *L, ScriptGameObjectBase *self, const char *upgrade, float condition) {
        lua_pushlightuserdata(L, &luabind_host_registry_key);
        lua_rawget(L, LUA_REGISTRYINDEX);
        void *host = lua_touserdata(L, -1);
        lua_pop(L, 1);
        return host && xray_rust_weapon_change(host, self->m_id, self->m_section, upgrade, condition);
    }
    static bool install_upgrade(lua_State *L, ScriptGameObjectBase *self, const char *id) {
        if (!id || !change(L, self, id, self->condition)) return false;
        self->upgrades.add(id);
        return true;
    }
    static void set_condition(lua_State *L, ScriptGameObjectBase *self, float value) {
        if (change(L, self, nullptr, value)) self->condition = value;
    }
    void set_weapon_details(int type, int flags) {
        ammo_type = type;
        addon_flags = flags;
    }
    float condition = 1.f;
    int remaining_uses = 0;
    const char *section_name() const { return m_section; }
    void set_identity(uint16_t id, uint16_t parent, int clsid, const char *section,
                      const char *name, float x, float y, float z) {
        m_id = id;
        m_parent_id = parent;
        m_script_clsid = clsid;
        copy_cstr(m_section, sizeof(m_section), section);
        copy_cstr(m_name, sizeof(m_name), name);
        m_position.set(x,y,z);
        m_enabled = parent == 0xffff;
        m_spawned = true;
    }
    void set_item_state(float wear, int count, int size, int uses, float x, float y, float z) {
        condition = wear;
        ammo_elapsed = static_cast<uint16_t>(count);
        capacity = static_cast<uint16_t>(size);
        remaining_uses = uses;
        m_angle.set(x,y,z);
    }
    ScriptGameObjectBase() = default;
    ~ScriptGameObjectBase() override = default;

    FactoryClient *construct() override {
        m_spawned = false;
        m_enabled = false;
        return this;
    }
};

#include "level_objects.inc"

// CActorCondition mirroring src/xrGame/ActorCondition_script.cpp
struct ScriptActorCondition {
    float m_health = 1.0f;
    float m_power = 1.0f;
    float m_max_power = 1.0f;
    float m_radiation = 0.0f;
    float m_psy_health = 1.0f;
    float m_satiety = 1.0f;
    float m_alcohol = 0.0f;
    float m_bleeding = 0.0f;

    static float clamp01(float v) { return v < 0.0f ? 0.0f : (v > 1.0f ? 1.0f : v); }

    float GetPower() const { return m_power; }
    void SetPower(float v) { m_power = clamp01(v); }
    void ChangePower(float v) { m_power = clamp01(m_power + v); }
    float GetMaxPower() const { return m_max_power; }
    void SetMaxPower(float v) { m_max_power = clamp01(v); }
    float GetRadiation() const { return m_radiation; }
    void ChangeRadiation(float v) { m_radiation = clamp01(m_radiation + v); }
    float GetPsyHealth() const { return m_psy_health; }
    void ChangePsyHealth(float v) { m_psy_health = clamp01(m_psy_health + v); }
    float GetSatiety() const { return m_satiety; }
    void ChangeSatiety(float v) { m_satiety = clamp01(m_satiety + v); }
    float GetAlcohol() const { return m_alcohol; }
    void ChangeAlcohol(float v) { m_alcohol = clamp01(m_alcohol + v); }
    void ChangeHealth(float v) { m_health = clamp01(m_health + v); }
    void ChangeBleeding(float v) { m_bleeding = clamp01(m_bleeding + v); }
    float BleedingSpeed() const { return m_bleeding; }
    bool IsLimping() const { return m_health < 0.1f || m_power < 0.2f; }
};

// CActor mirroring src/xrGame/actor_script.cpp & Actor.cpp
struct ScriptActor : ScriptGameObjectBase {
    ScriptActorCondition m_conditions;
    bool m_inventory_disabled = false;

    ScriptActor() = default;
    FactoryClient *construct() override {
        ScriptGameObjectBase::construct();
        m_inventory_disabled = false;
        return this;
    }
    ScriptActorCondition *conditions() { return &m_conditions; }
    bool inventory_disabled() const { return m_inventory_disabled; }
    void set_inventory_disabled(bool value) { m_inventory_disabled = value; }
};

// Client weapon classes registered by class_registrator.script
// Each derives from CGameObject matching Weapon*.cpp::script_register
struct ScriptWeaponBinoculars : ScriptGameObjectBase {};
struct ScriptWeaponKnife : ScriptGameObjectBase {};
struct ScriptWeaponBM16 : ScriptGameObjectBase {};
struct ScriptWeaponGroza : ScriptGameObjectBase {};
struct ScriptWeaponSVD : ScriptGameObjectBase {};
struct ScriptWeaponAK74 : ScriptGameObjectBase {};
struct ScriptWeaponLR300 : ScriptGameObjectBase {};
struct ScriptWeaponHPSA : ScriptGameObjectBase {};
struct ScriptWeaponPM : ScriptGameObjectBase {};
// F1.cpp and RGD5.cpp export distinct construction-only types. Their
// CMissile state machine runs in the Rust HUD and projectile manager.
// CBolt::Useful reflects the CanTake flag on the actual projectile. An
// unlimited actor keeps the held item and ejects a non-recoverable shell.
struct ScriptBolt final : ScriptGameObjectBase {
    bool can_take = true;
    bool useful() const { return can_take; }
};
struct ScriptF1 final : ScriptGameObjectBase {};
struct ScriptRGD5 final : ScriptGameObjectBase {};
struct ScriptWeaponAmmo : ScriptGameObjectBase {
    int box_curr() const { return ammo_elapsed; }
    int box_size() const { return capacity; }
};
template<int Flag> struct ScriptWeaponAddon : ScriptGameObjectBase {
    int addon_mask() const { return Flag; }
};
struct ScriptFoodItem : ScriptGameObjectBase {
    int GetRemainingUses() const { return remaining_uses; }
    bool Empty() const { return remaining_uses <= 0; }
};
struct ScriptWeaponRG6 : ScriptGameObjectBase {};
struct ScriptWeaponRPG7 : ScriptGameObjectBase {};
struct ScriptWeaponShotgun : ScriptGameObjectBase {};
struct ScriptWeaponAutomaticShotgun : ScriptGameObjectBase {};
struct ScriptWeaponSVU : ScriptGameObjectBase {};
struct ScriptWeaponUSP45 : ScriptGameObjectBase {};
struct ScriptWeaponVal : ScriptGameObjectBase {};
struct ScriptWeaponVintorez : ScriptGameObjectBase {};
struct ScriptWeaponWalther : ScriptGameObjectBase {};

// Server entity base interfaces mirroring src/xrServerEntities/xrServer_Objects_script.cpp
struct IPureAlifeLoadObject { virtual ~IPureAlifeLoadObject() = default; };
struct IPureAlifeSaveObject { virtual ~IPureAlifeSaveObject() = default; };
struct IPureAlifeLoadSaveObject : IPureAlifeLoadObject, IPureAlifeSaveObject {};
struct IPureServerObject : IPureAlifeLoadSaveObject {};
struct CPureServerObject : IPureServerObject {};

static void copy_cstr(char *dst, size_t cap, const char *src) {
    if (cap == 0) return;
    if (!src) { dst[0] = '\0'; return; }
    size_t n = std::strlen(src);
    if (n >= cap) n = cap - 1;
    std::memcpy(dst, src, n);
    dst[n] = '\0';
}

// CSE_Abstract mirroring src/xrServerEntities/xrServer_Objects_script.cpp
struct CseAbstract : CPureServerObject {
    uint16_t m_id = 0xffff;
    uint16_t m_parent_id = 0xffff;
    uint16_t m_script_version = 12;
    int m_script_clsid = -1;
    char m_section[128] = {};
    char m_name[128] = {};
    XrayScriptVector m_position;
    XrayScriptVector m_angle;

    luabind::object m_spawn_ini;
    void set_spawn_ini(const luabind::object &ini) { m_spawn_ini = ini; }
    static luabind::object spawn_ini(lua_State *L, CseAbstract *self) {
        if (!self->m_spawn_ini.is_valid()) {
            lua_getglobal(L, "ini_file");
            lua_newtable(L);
            lua_pushliteral(L, "");
            lua_setfield(L, -2, "custom_data");
            lua_call(L, 1, 1);
            luabind::object ini(L);
            ini.set();
            self->m_spawn_ini = ini;
        }
        return self->m_spawn_ini;
    }

    explicit CseAbstract(const char *section) {
        copy_cstr(m_section, sizeof(m_section), section);
        copy_cstr(m_name, sizeof(m_name), section);
    }
    ~CseAbstract() override = default;

    const char *section_name() const { return m_section; }
    const char *name() const { return m_name; }
    int clsid() const { return m_script_clsid; }
    virtual CseAbstract *init() { return this; }
    virtual void STATE_Read(const luabind::object &, int) {}
    virtual void STATE_Read_1(const luabind::object &) {}
    virtual void STATE_Write(const luabind::object &) {}
    virtual void UPDATE_Read(const luabind::object &) {}
    virtual void UPDATE_Write(const luabind::object &) {}

    void set_internal_state(uint16_t id, uint16_t parent_id, int script_clsid, const char *name_val,
                            float px, float py, float pz, float ax, float ay, float az) {
        m_id = id;
        m_parent_id = parent_id;
        m_script_clsid = script_clsid;
        if (name_val && *name_val) copy_cstr(m_name, sizeof(m_name), name_val);
        m_position.set(px, py, pz);
        m_angle.set(ax, ay, az);
    }
};

struct CseVisual {
    char m_visual_name[256] = {};
    virtual ~CseVisual() = default;
    const char *visual_name() const { return m_visual_name; }
    void set_visual_name(const char *name) {
        if (name && *name) copy_cstr(m_visual_name, sizeof(m_visual_name), name);
    }
};

struct CseShape { virtual ~CseShape() = default; };
struct CseMotion { virtual ~CseMotion() = default; };
struct CsePhSkeleton { virtual ~CsePhSkeleton() = default; };

struct CseAlifeObject : CseAbstract {
    bool m_bOnline = false;
    bool m_bMoveOffline = false;
    bool m_bVisibleForMap = true;
    bool m_bCanSwitchOnline = true;
    bool m_bCanSwitchOffline = true;
    bool m_bUseAiLocations = true;
    bool m_bCanSave = true;
    bool m_bInteractive = false;
    uint32_t m_tNodeID = 0xffffffffu;
    uint16_t m_tGraphID = 0xffffu;
    uint32_t m_story_id = 0xffffffffu;

    explicit CseAlifeObject(const char *section) : CseAbstract(section) {}
    void set_location(bool online, uint32_t node, uint16_t graph, uint32_t story) {
        m_bOnline = online;
        m_tNodeID = node;
        m_tGraphID = graph;
        m_story_id = story;
    }

    bool move_offline_get() const { return m_bMoveOffline; }
    void move_offline_set(bool v) { m_bMoveOffline = v; }
    bool visible_for_map_get() const { return m_bVisibleForMap; }
    void visible_for_map_set(bool v) { m_bVisibleForMap = v; }
    void can_switch_online_set(bool v) { m_bCanSwitchOnline = v; }
    void can_switch_offline_set(bool v) { m_bCanSwitchOffline = v; }
    void use_ai_locations_set(bool v) { m_bUseAiLocations = v; }
    virtual bool used_ai_locations() const { return m_bUseAiLocations; }
    virtual bool can_save() const { return m_bCanSave; }
    virtual bool can_switch_online() const { return m_bCanSwitchOnline; }
    virtual bool can_switch_offline() const { return m_bCanSwitchOffline; }
    virtual bool interactive() const { return m_bInteractive; }
};

struct CseAlifeDynamicObject : CseAlifeObject {
    bool m_registered = false;
    bool m_before_registered = false;
    bool m_spawned = false;
    bool m_keep_saved_data = false;

    explicit CseAlifeDynamicObject(const char *section) : CseAlifeObject(section) {}

    virtual void on_spawn() { m_spawned = true; }
    virtual void on_before_register() { m_before_registered = true; }
    virtual void on_register() { m_registered = true; }
    virtual void on_unregister() { m_registered = false; }
    virtual bool keep_saved_data_anyway() const { return m_keep_saved_data; }
    virtual void switch_online() { m_bOnline = true; }
    virtual void switch_offline() { m_bOnline = false; }
};

struct CseSmartCover : CseAlifeDynamicObject {
    using CseAlifeDynamicObject::CseAlifeDynamicObject;
};

struct CseSmartZone : CseAlifeDynamicObject {
    using CseAlifeDynamicObject::CseAlifeDynamicObject;
};

struct ScriptSchedulableObject {
    virtual ~ScriptSchedulableObject() = default;
};

struct CseAlifeSchedulable : ScriptSchedulableObject {};

struct CseAlifeOnlineOfflineGroup : CseAlifeDynamicObject, CseAlifeSchedulable {
    using TerrainMask = std::array<uint8_t, 4>;
    std::set<uint16_t> members;
    std::vector<TerrainMask> terrain;

    explicit CseAlifeOnlineOfflineGroup(const char *section) : CseAlifeDynamicObject(section) {
        m_bUseAiLocations = false;
    }

    uint16_t commander_id() const { return members.empty() ? 0xffff : *members.begin(); }
    unsigned int npc_count() const { return static_cast<unsigned int>(members.size()); }

    void replace_members(const luabind::object &ids) {
        std::set<uint16_t> incoming;
        lua_State *L = ids.lua_state();
        ids.pushvalue();
        if (!lua_istable(L, -1)) {
            lua_pop(L, 1);
            return;
        }
        const size_t count = lua_objlen(L, -1);
        for (size_t i = 1; i <= count; ++i) {
            lua_rawgeti(L, -1, static_cast<int>(i));
            const int id = lua_tointeger(L, -1);
            if (!lua_isnumber(L, -1) || id < 0 || id >= 0xffff) {
                lua_pop(L, 2);
                return;
            }
            incoming.insert(static_cast<uint16_t>(id));
            lua_pop(L, 1);
        }
        lua_pop(L, 1);
        members.swap(incoming);
        m_bUseAiLocations = !members.empty();
    }

    static int next_member(lua_State *L) {
        const int index = lua_tointeger(L, lua_upvalueindex(2)) + 1;
        lua_pushinteger(L, index);
        lua_replace(L, lua_upvalueindex(2));
        lua_rawgeti(L, lua_upvalueindex(1), index);
        if (lua_isnil(L, -1))
            return 0;
        const int id = lua_tointeger(L, -1);
        lua_newtable(L);
        lua_pushinteger(L, id);
        lua_setfield(L, -2, "id");
        push_retained_server_object(L, id);
        lua_setfield(L, -2, "object");
        return 1;
    }

    static luabind::object squad_members(lua_State *L, const CseAlifeOnlineOfflineGroup *self) {
        lua_createtable(L, static_cast<int>(self->members.size()), 0);
        int index = 1;
        for (const uint16_t id : self->members) {
            lua_pushinteger(L, id);
            lua_rawseti(L, -2, index++);
        }
        lua_pushinteger(L, 0);
        lua_pushcclosure(L, next_member, 2);
        luabind::object iterator(L);
        iterator.set();
        return iterator;
    }

    static void change_member(lua_State *L, CseAlifeOnlineOfflineGroup *self, uint16_t member, bool attach) {
        lua_pushlightuserdata(L, &luabind_host_registry_key);
        lua_rawget(L, LUA_REGISTRYINDEX);
        void *host = lua_touserdata(L, -1);
        lua_pop(L, 1);
        ScriptSquadLocation location{};
        if (!xray_rust_change_script_squad_member(host, self->m_id, member, attach, &location)) {
            luaL_error(L, "ALife could not %s member %d %s squad %d",
                       attach ? "register" : "unregister", member, attach ? "in" : "from", self->m_id);
            return;
        }
        if (attach)
            self->members.insert(member);
        else
            self->members.erase(member);
        self->m_position.set(location.position[0], location.position[1], location.position[2]);
        self->m_bUseAiLocations = !self->members.empty();
        self->set_location(location.online != 0, location.level_vertex, location.game_vertex, self->m_story_id);
    }

    static void register_member(lua_State *L, CseAlifeOnlineOfflineGroup *self, uint16_t member) {
        change_member(L, self, member, true);
    }

    static void unregister_member(lua_State *L, CseAlifeOnlineOfflineGroup *self, uint16_t member) {
        change_member(L, self, member, false);
    }

    void add_location_type(const char *line) {
        // setup_location_types_line groups comma-separated location IDs in sets of four.
        TerrainMask mask;
        size_t used = 0;
        const size_t before = terrain.size();
        for (const char *entry = line; entry && *entry; ) {
            mask[used++] = static_cast<uint8_t>(std::strtol(entry, nullptr, 10));
            if (used == mask.size()) {
                terrain.push_back(mask);
                used = 0;
            }
            const char *separator = std::strchr(entry, ',');
            entry = separator ? separator + 1 : nullptr;
        }
        if (terrain.size() == before) {
            mask.fill(255);
            terrain.push_back(mask);
        }
    }

    void clear_location_types() { terrain.clear(); }
};

struct CseAlifeDynamicObjectVisual : CseAlifeDynamicObject, CseVisual {
    explicit CseAlifeDynamicObjectVisual(const char *section) : CseAlifeDynamicObject(section) {}
};

struct CseAlifeCreatureAbstract : CseAlifeDynamicObjectVisual {
    uint8_t s_team = 0;
    uint8_t s_squad = 0;
    uint8_t s_group = 0;
    float fHealth = 1.0f;
    ScriptRotation o_torso_rot;

    explicit CseAlifeCreatureAbstract(const char *section) : CseAlifeDynamicObjectVisual(section) {}

    float health() const { return fHealth; }
    bool alive() const { return fHealth > 0.0f; }
    uint8_t g_team() const { return s_team; }
    uint8_t g_squad() const { return s_squad; }
    uint8_t g_group() const { return s_group; }
    virtual void on_death(CseAbstract *) { fHealth = 0.0f; }
    ScriptRotation *o_torso() { return &o_torso_rot; }
};

// se_monster:on_register disables independent task choice before SIMBOARD
// takes over. Keep that switch on the monster, not in global Lua state.
struct ScriptMonsterBrain {
    bool independent_tasks = true;
    void can_choose_alife_tasks(bool enabled) { independent_tasks = enabled; }
};

struct CseAlifeMonsterAbstract : CseAlifeCreatureAbstract, CseAlifeSchedulable {
    using CseAlifeCreatureAbstract::CseAlifeCreatureAbstract;
    ScriptMonsterBrain monster_brain;
    uint16_t group_id = 0xffff;
    uint16_t smart_id = 0xffff;
    bool task_reached = false;

    ScriptMonsterBrain *brain() { return &monster_brain; }
    uint16_t smart_terrain_id() const { return smart_id; }
    void clear_smart_terrain() { smart_id = 0xffff; }
    void smart_terrain_task_activate() { task_reached = true; }
    void smart_terrain_task_deactivate() { task_reached = false; }
};

struct CseAlifeMonsterBase : CseAlifeMonsterAbstract, CsePhSkeleton {
    using CseAlifeMonsterAbstract::CseAlifeMonsterAbstract;
};

struct CseHumanStalker : CseAlifeMonsterAbstract, CsePhSkeleton {
    using CseAlifeMonsterAbstract::CseAlifeMonsterAbstract;
};

struct CseAlifeTraderAbstract {
    char m_community[64] = "actor";
    char m_profile[128] = "actor";
    char m_character_name[128] = "";
    char m_character_name_str[128] = "";
    char m_icon_name[128] = "";
    int m_rank = 0;
    int m_reputation = 0;

    virtual ~CseAlifeTraderAbstract() = default;
    const char *community() const { return m_community; }
    const char *profile_name() const { return m_profile; }
    void set_profile_name(const char *s) { copy_cstr(m_profile, sizeof(m_profile), s); }
    const char *character_name() const { return m_character_name; }
    const char *character_name_str() const { return m_character_name_str; }
    void set_character_name(const char *s) {
        copy_cstr(m_character_name_str, sizeof(m_character_name_str), s);
        copy_cstr(m_character_name, sizeof(m_character_name), s);
    }
    int rank() const { return m_rank; }
    void set_rank(int r) { m_rank = r; }
    int reputation() const { return m_reputation; }
    const char *character_icon() const { return m_icon_name; }
};

struct CseAlifeTrader : CseAlifeDynamicObjectVisual, CseAlifeTraderAbstract {
    using CseAlifeDynamicObjectVisual::CseAlifeDynamicObjectVisual;
};

struct CseAlifeCreatureActor : CseAlifeCreatureAbstract, CseAlifeTraderAbstract, CsePhSkeleton {
    uint16_t m_holderID = 0xffff;
    float fRadiation = 0.0f;
    uint16_t mstate = 0;

    explicit CseAlifeCreatureActor(const char *section) : CseAlifeCreatureAbstract(section) {
        m_bCanSwitchOffline = false;
        m_bCanSwitchOnline = true;
    }
    CseAbstract *init() override { return this; }
};

struct CseAlifeInventoryItem {
    float m_fCondition = 1.0f;
    virtual ~CseAlifeInventoryItem() = default;
    WeaponUpgradeSet upgrades;
    bool has_upgrade(const char *id) const { return upgrades.has(id); }
    void add_upgrade(const char *id) { upgrades.add(id); }
    void clear_upgrades() { upgrades.ids.clear(); }
    float get_condition() const { return m_fCondition; }
    void set_condition(float v) { if (v >= 0.0f && v <= 1.0f) m_fCondition = v; }
};

struct CseAlifeItem : CseAlifeDynamicObjectVisual, CseAlifeInventoryItem {
    explicit CseAlifeItem(const char *section) : CseAlifeDynamicObjectVisual(section) {}
    virtual bool bfUseful() { return true; }
};

struct CseAlifeItemTorch : CseAlifeItem { explicit CseAlifeItemTorch(const char *s) : CseAlifeItem(s) {} };
struct CseAlifeItemAmmo : CseAlifeItem { explicit CseAlifeItemAmmo(const char *s) : CseAlifeItem(s) {}
    uint16_t a_elapsed = 0, box_size = 0;
    void set_box(int size, int count) {
        box_size = static_cast<uint16_t>(size);
        a_elapsed = static_cast<uint16_t>(count);
    }
};
struct CseAlifeItemPDA : CseAlifeItem { explicit CseAlifeItemPDA(const char *s) : CseAlifeItem(s) {} };
struct CseAlifeItemDetector : CseAlifeItem { explicit CseAlifeItemDetector(const char *s) : CseAlifeItem(s) {} };
struct CseAlifeItemBolt : CseAlifeItem {
    explicit CseAlifeItemBolt(const char *s) : CseAlifeItem(s) {}
    bool can_save() const override { return false; }
};
struct CseAlifeItemGrenade : CseAlifeItem { explicit CseAlifeItemGrenade(const char *s) : CseAlifeItem(s) {} };
struct CseAlifeItemExplosive : CseAlifeItem { explicit CseAlifeItemExplosive(const char *s) : CseAlifeItem(s) {} };
struct CseAlifeItemCustomOutfit : CseAlifeItem { explicit CseAlifeItemCustomOutfit(const char *s) : CseAlifeItem(s) {} };
struct CseAlifeItemHelmet : CseAlifeItem { explicit CseAlifeItemHelmet(const char *s) : CseAlifeItem(s) {} };

struct CseAlifeItemWeapon : CseAlifeItem {
    uint16_t a_elapsed = 0;
    uint16_t m_ammo_magsize = 0;
    explicit CseAlifeItemWeapon(const char *s) : CseAlifeItem(s) {}
    void clone_addons(CseAlifeItemWeapon *parent) { if (parent) addon_flags = parent->addon_flags; }
    void set_ammo_elapsed(int count) { a_elapsed = count < 0 ? 0 : static_cast<uint16_t>(count); }
    int ammo_type = 0, addon_flags = 0;
    void set_magazine(int size, int count, int type, int flags) {
        ammo_type = type;
        addon_flags = flags;
        m_ammo_magsize = static_cast<uint16_t>(size);
        set_ammo_elapsed(count);
    }
    int get_ammo_elapsed() const { return a_elapsed; }
    int get_ammo_magsize() const { return m_ammo_magsize; }
};
struct CseAlifeItemWeaponShotGun : CseAlifeItemWeapon { explicit CseAlifeItemWeaponShotGun(const char *s) : CseAlifeItemWeapon(s) {} };
struct CseAlifeItemWeaponAutoShotGun : CseAlifeItemWeapon { explicit CseAlifeItemWeaponAutoShotGun(const char *s) : CseAlifeItemWeapon(s) {} };
struct CseAlifeItemWeaponMagazined : CseAlifeItemWeapon { explicit CseAlifeItemWeaponMagazined(const char *s) : CseAlifeItemWeapon(s) {} };
struct CseAlifeItemWeaponMagazinedWGL : CseAlifeItemWeaponMagazined { explicit CseAlifeItemWeaponMagazinedWGL(const char *s) : CseAlifeItemWeaponMagazined(s) {} };

struct CseAlifeObjectPhysic : CseAlifeDynamicObjectVisual, CsePhSkeleton {
    explicit CseAlifeObjectPhysic(const char *s) : CseAlifeDynamicObjectVisual(s) {}
    void set_yaw(float yaw) { m_angle.y = yaw; }
};
struct CseAlifeObjectHangingLamp : CseAlifeDynamicObjectVisual, CsePhSkeleton {
    explicit CseAlifeObjectHangingLamp(const char *s) : CseAlifeDynamicObjectVisual(s) {}
};
struct CseAlifeInventoryBox : CseAlifeDynamicObjectVisual {
    explicit CseAlifeInventoryBox(const char *s) : CseAlifeDynamicObjectVisual(s) {}
};
struct CseAlifeMountedWeapon : CseAlifeDynamicObjectVisual {
    explicit CseAlifeMountedWeapon(const char *s) : CseAlifeDynamicObjectVisual(s) {}
};

// Luabind wrappers allowing Lua subclasses (`se_actor`, `se_weapon_*`, etc.) to override hooks
template <typename Base>
struct CseDynamicWrapper : Base, luabind::wrap_base {
    explicit CseDynamicWrapper(const char *section) : Base(section) {}
    CseAbstract *init() override { return call<CseAbstract*>("init"); }
    static CseAbstract *init_static(Base *p) { return p->Base::init(); }
    void STATE_Read(const luabind::object &pkt, int size) override { call<void>("STATE_Read", pkt, size); }
    static void STATE_Read_static(Base *p, const luabind::object &pkt, int size) { p->Base::STATE_Read(pkt, size); }
    void STATE_Write(const luabind::object &pkt) override { call<void>("STATE_Write", pkt); }
    static void STATE_Write_static(Base *p, const luabind::object &pkt) { p->Base::STATE_Write(pkt); }
    void UPDATE_Read(const luabind::object &pkt) override { call<void>("UPDATE_Read", pkt); }
    static void UPDATE_Read_static(Base *p, const luabind::object &pkt) { p->Base::UPDATE_Read(pkt); }
    void UPDATE_Write(const luabind::object &pkt) override { call<void>("UPDATE_Write", pkt); }
    static void UPDATE_Write_static(Base *p, const luabind::object &pkt) { p->Base::UPDATE_Write(pkt); }
    void on_spawn() override { call<void>("on_spawn"); }
    static void on_spawn_static(Base *p) { p->Base::on_spawn(); }
    void on_before_register() override { call<void>("on_before_register"); }
    static void on_before_register_static(Base *p) { p->Base::on_before_register(); }
    void on_register() override { call<void>("on_register"); }
    static void on_register_static(Base *p) { p->Base::on_register(); }
    void on_unregister() override { call<void>("on_unregister"); }
    static void on_unregister_static(Base *p) { p->Base::on_unregister(); }
    bool can_switch_online() const override { return call<bool>("can_switch_online"); }
    static bool can_switch_online_static(const Base *p) { return p->Base::can_switch_online(); }
    bool can_switch_offline() const override { return call<bool>("can_switch_offline"); }
    static bool can_switch_offline_static(const Base *p) { return p->Base::can_switch_offline(); }
    bool can_save() const override { return call<bool>("can_save"); }
    static bool can_save_static(const Base *p) { return p->Base::can_save(); }
    bool used_ai_locations() const override { return call<bool>("used_ai_locations"); }
    static bool used_ai_locations_static(const Base *p) { return p->Base::used_ai_locations(); }
    bool interactive() const override { return call<bool>("interactive"); }
    static bool interactive_static(const Base *p) { return p->Base::interactive(); }
    bool keep_saved_data_anyway() const override { return call<bool>("keep_saved_data_anyway"); }
    static bool keep_saved_data_anyway_static(const Base *p) { return p->Base::keep_saved_data_anyway(); }
    void switch_online() override { call<void>("switch_online"); }
    static void switch_online_static(Base *p) { p->Base::switch_online(); }
    void switch_offline() override { call<void>("switch_offline"); }
    static void switch_offline_static(Base *p) { p->Base::switch_offline(); }
};

#define REGISTER_CSE_DYNAMIC_METHODS(ClassType, WrapType) \
    .def(constructor<const char*>()) \
    .def("init", &ClassType::init, &WrapType::init_static, return_reference_to<1>()) \
    .def("STATE_Read", &ClassType::STATE_Read, &WrapType::STATE_Read_static) \
    .def("STATE_Write", &ClassType::STATE_Write, &WrapType::STATE_Write_static) \
    .def("UPDATE_Read", &ClassType::UPDATE_Read, &WrapType::UPDATE_Read_static) \
    .def("UPDATE_Write", &ClassType::UPDATE_Write, &WrapType::UPDATE_Write_static) \
    .def("on_spawn", &ClassType::on_spawn, &WrapType::on_spawn_static) \
    .def("on_before_register", &ClassType::on_before_register, &WrapType::on_before_register_static) \
    .def("on_register", &ClassType::on_register, &WrapType::on_register_static) \
    .def("on_unregister", &ClassType::on_unregister, &WrapType::on_unregister_static) \
    .def("can_switch_online", (bool (CseAlifeObject::*)() const)&CseAlifeObject::can_switch_online, &WrapType::can_switch_online_static) \
    .def("can_switch_offline", (bool (CseAlifeObject::*)() const)&CseAlifeObject::can_switch_offline, &WrapType::can_switch_offline_static) \
    .def("can_save", &ClassType::can_save, &WrapType::can_save_static) \
    .def("used_ai_locations", &ClassType::used_ai_locations, &WrapType::used_ai_locations_static) \
    .def("interactive", &ClassType::interactive, &WrapType::interactive_static) \
    .def("keep_saved_data_anyway", &ClassType::keep_saved_data_anyway, &WrapType::keep_saved_data_anyway_static) \
    .def("switch_online", &ClassType::switch_online, &WrapType::switch_online_static) \
    .def("switch_offline", &ClassType::switch_offline, &WrapType::switch_offline_static)

int register_entities(lua_State *L) {
    using namespace luabind;
    module(L, "level")[
        def("vertex_id", &level_node_id, raw<1>()),
        def("vertex_position", &level_node_position, raw<1>())
    ];
    module(L)[
        class_<ScriptSheduled>("ISheduled"),
        class_<ScriptCollidable>("ICollidable"),
        class_<ScriptRenderable>("IRenderable"),
        class_<ScriptRotation>("SRotation")
            .def(constructor<>())
            .def_readwrite("pitch", &ScriptRotation::pitch)
            .def_readwrite("yaw", &ScriptRotation::yaw)
            .def_readwrite("roll", &ScriptRotation::roll),
        class_<ScriptGameObjectBase, bases<FactoryClient, ScriptSheduled, ScriptCollidable, ScriptRenderable>>("CGameObject")
            .def(constructor<>())
            .def("_construct", &ScriptGameObjectBase::construct, return_reference_to<1>())
            .def("_set_identity", &ScriptGameObjectBase::set_identity)
            .def("_set_item_state", &ScriptGameObjectBase::set_item_state)
            .def("_set_operation", &ScriptGameObjectBase::set_operation)
            .def("_mirror_upgrade", &ScriptGameObjectBase::mirror_upgrade)
            .def("install_upgrade", &ScriptGameObjectBase::install_upgrade, luabind::raw<1>())
            .def("has_upgrade", &ScriptGameObjectBase::has_upgrade)
            .def("set_condition", &ScriptGameObjectBase::set_condition, luabind::raw<1>())
            .def("weapon_in_grenade_mode", &ScriptGameObjectBase::weapon_in_grenade_mode)
            .def("get_ammo_in_magazine", &ScriptGameObjectBase::get_ammo_in_magazine)
            .def("is_misfire", &ScriptGameObjectBase::is_misfire)
            .def_readonly("fire_mode_index", &ScriptGameObjectBase::mode)
            .def("_set_weapon_details", &ScriptGameObjectBase::set_weapon_details)
            .def_readonly("ammo_type", &ScriptGameObjectBase::ammo_type)
            .def_readonly("addon_flags", &ScriptGameObjectBase::addon_flags)
            .def("section_name", &ScriptGameObjectBase::section_name)
            .def("id", &ScriptGameObjectBase::id)
            .def("_retire_client", &ScriptGameObjectBase::retire)
            .def("game_vertex_id", &ScriptGameObjectBase::game_vertex, luabind::raw<1>())
            .def("accessible", &accessible_node, luabind::raw<1>())
            .def("accessible", &accessible_point, luabind::raw<1>())
            .def("accessible_nearest", &accessible_nearest, luabind::raw<1>() + luabind::out_value<4>())
            .def("set_dest_level_vertex_id", &set_level_destination, luabind::raw<1>())
            .def("level_vertex_id", &ScriptGameObjectBase::level_vertex, luabind::raw<1>())
            .def_readonly("parent_id", &ScriptGameObjectBase::m_parent_id)
            .def("position", &ScriptGameObjectBase::position, luabind::raw<1>())
            .def_readonly("condition", &ScriptGameObjectBase::condition)
            .def_readonly("ammo_elapsed", &ScriptGameObjectBase::ammo_elapsed)
            .def_readonly("ammo_mag_size", &ScriptGameObjectBase::capacity),
        class_<ScriptBolt, ScriptGameObjectBase>("CBolt").def(constructor<>())
            .def("Useful", &ScriptBolt::useful)
            .def_readwrite("_can_take", &ScriptBolt::can_take),
        class_<ScriptF1, ScriptGameObjectBase>("CF1").def(constructor<>()),
        class_<ScriptRGD5, ScriptGameObjectBase>("CRGD5").def(constructor<>()),
        class_<ScriptWeaponAmmo, ScriptGameObjectBase>("CWeaponAmmo")
            .def(constructor<>())
            .def("box_curr", &ScriptWeaponAmmo::box_curr)
            .def("box_size", &ScriptWeaponAmmo::box_size),
        class_<ScriptWeaponAddon<1>, ScriptGameObjectBase>("CScope")
            .def(constructor<>()).def("addon_mask", &ScriptWeaponAddon<1>::addon_mask),
        class_<ScriptWeaponAddon<2>, ScriptGameObjectBase>("CGrenadeLauncher")
            .def(constructor<>()).def("addon_mask", &ScriptWeaponAddon<2>::addon_mask),
        class_<ScriptWeaponAddon<4>, ScriptGameObjectBase>("CSilencer")
            .def(constructor<>()).def("addon_mask", &ScriptWeaponAddon<4>::addon_mask),
        class_<ScriptFoodItem, ScriptGameObjectBase>("CFoodItem")
            .def(constructor<>())
            .def("GetRemainingUses", &ScriptFoodItem::GetRemainingUses)
            .def("Empty", &ScriptFoodItem::Empty),
        class_<ScriptActorCondition>("CActorCondition")
            .def(constructor<>())
            .def("GetPower", &ScriptActorCondition::GetPower)
            .def("SetPower", &ScriptActorCondition::SetPower)
            .def("ChangePower", &ScriptActorCondition::ChangePower)
            .def("GetMaxPower", &ScriptActorCondition::GetMaxPower)
            .def("SetMaxPower", &ScriptActorCondition::SetMaxPower)
            .def("GetRadiation", &ScriptActorCondition::GetRadiation)
            .def("ChangeRadiation", &ScriptActorCondition::ChangeRadiation)
            .def("GetPsyHealth", &ScriptActorCondition::GetPsyHealth)
            .def("ChangePsyHealth", &ScriptActorCondition::ChangePsyHealth)
            .def("GetSatiety", &ScriptActorCondition::GetSatiety)
            .def("ChangeSatiety", &ScriptActorCondition::ChangeSatiety)
            .def("GetAlcohol", &ScriptActorCondition::GetAlcohol)
            .def("ChangeAlcohol", &ScriptActorCondition::ChangeAlcohol)
            .def("ChangeHealth", &ScriptActorCondition::ChangeHealth)
            .def("ChangeBleeding", &ScriptActorCondition::ChangeBleeding)
            .def("BleedingSpeed", &ScriptActorCondition::BleedingSpeed)
            .def("IsLimping", &ScriptActorCondition::IsLimping),
        class_<ScriptActor, ScriptGameObjectBase>("CActor")
            .def(constructor<>())
            .def("conditions", &ScriptActor::conditions)
            .def("inventory_disabled", &ScriptActor::inventory_disabled)
            .def("set_inventory_disabled", &ScriptActor::set_inventory_disabled),
        class_<ScriptWeaponBinoculars, ScriptGameObjectBase>("CWeaponBinoculars").def(constructor<>()),
        class_<ScriptWeaponKnife, ScriptGameObjectBase>("CWeaponKnife").def(constructor<>()),
        class_<ScriptWeaponBM16, ScriptGameObjectBase>("CWeaponBM16").def(constructor<>()),
        class_<ScriptWeaponGroza, ScriptGameObjectBase>("CWeaponGroza").def(constructor<>()),
        class_<ScriptWeaponSVD, ScriptGameObjectBase>("CWeaponSVD").def(constructor<>()),
        class_<ScriptWeaponAK74, ScriptGameObjectBase>("CWeaponAK74").def(constructor<>()),
        class_<ScriptWeaponLR300, ScriptGameObjectBase>("CWeaponLR300").def(constructor<>()),
        class_<ScriptWeaponHPSA, ScriptGameObjectBase>("CWeaponHPSA").def(constructor<>()),
        class_<ScriptWeaponPM, ScriptGameObjectBase>("CWeaponPM").def(constructor<>()),
        class_<ScriptWeaponRG6, ScriptGameObjectBase>("CWeaponRG6").def(constructor<>()),
        class_<ScriptWeaponRPG7, ScriptGameObjectBase>("CWeaponRPG7").def(constructor<>()),
        class_<ScriptWeaponShotgun, ScriptGameObjectBase>("CWeaponShotgun").def(constructor<>()),
        class_<ScriptWeaponAutomaticShotgun, ScriptGameObjectBase>("CWeaponAutomaticShotgun").def(constructor<>()),
        class_<ScriptWeaponSVU, ScriptGameObjectBase>("CWeaponSVU").def(constructor<>()),
        class_<ScriptWeaponUSP45, ScriptGameObjectBase>("CWeaponUSP45").def(constructor<>()),
        class_<ScriptWeaponVal, ScriptGameObjectBase>("CWeaponVal").def(constructor<>()),
        class_<ScriptWeaponVintorez, ScriptGameObjectBase>("CWeaponVintorez").def(constructor<>()),
        class_<ScriptWeaponWalther, ScriptGameObjectBase>("CWeaponWalther").def(constructor<>()),

        // Server base hierarchy
        class_<IPureAlifeLoadObject>("ipure_alife_load_object"),
        class_<IPureAlifeSaveObject>("ipure_alife_save_object"),
        class_<IPureAlifeLoadSaveObject, bases<IPureAlifeLoadObject, IPureAlifeSaveObject>>("ipure_alife_load_save_object"),
        class_<IPureServerObject, IPureAlifeLoadSaveObject>("ipure_server_object"),
        class_<CPureServerObject, IPureServerObject>("cpure_server_object"),
        class_<CseVisual>("cse_visual")
            .def("visual_name", &CseVisual::visual_name)
            .def("set_visual_name", &CseVisual::set_visual_name),
        class_<CseShape>("cse_shape"),
        class_<CseMotion>("cse_motion"),
        class_<CsePhSkeleton>("cse_ph_skeleton"),
        class_<CseAbstract, CPureServerObject>("cse_abstract")
            .def_readonly("id", &CseAbstract::m_id)
            .def_readonly("parent_id", &CseAbstract::m_parent_id)
            .def_readonly("script_version", &CseAbstract::m_script_version)
            .def_readwrite("position", &CseAbstract::m_position)
            .def_readwrite("angle", &CseAbstract::m_angle)
            .def("section_name", &CseAbstract::section_name)
            .def("name", &CseAbstract::name)
            .def("clsid", &CseAbstract::clsid)
            .def("spawn_ini", &CseAbstract::spawn_ini, luabind::raw<1>())
            .def("_set_spawn_ini", &CseAbstract::set_spawn_ini)
            .def("_set_state", &CseAbstract::set_internal_state),
        class_<CseAlifeObject, CseAbstract>("cse_alife_object")
            .def("_set_location", &CseAlifeObject::set_location)
            .def_readonly("online", &CseAlifeObject::m_bOnline)
            .def_readonly("m_level_vertex_id", &CseAlifeObject::m_tNodeID)
            .def_readonly("m_game_vertex_id", &CseAlifeObject::m_tGraphID)
            .def_readonly("m_story_id", &CseAlifeObject::m_story_id)
            .def("move_offline", &CseAlifeObject::move_offline_get)
            .def("move_offline", &CseAlifeObject::move_offline_set)
            .def("visible_for_map", &CseAlifeObject::visible_for_map_get)
            .def("visible_for_map", &CseAlifeObject::visible_for_map_set)
            .def("can_switch_online", (void (CseAlifeObject::*)(bool))&CseAlifeObject::can_switch_online_set)
            .def("can_switch_offline", (void (CseAlifeObject::*)(bool))&CseAlifeObject::can_switch_offline_set)
            .def("use_ai_locations", &CseAlifeObject::use_ai_locations_set),
        class_<CseAlifeDynamicObject, CseDynamicWrapper<CseAlifeDynamicObject>, CseAlifeObject>("cse_alife_dynamic_object")
            REGISTER_CSE_DYNAMIC_METHODS(CseAlifeDynamicObject, CseDynamicWrapper<CseAlifeDynamicObject>),
        class_<CseSmartCover, CseDynamicWrapper<CseSmartCover>, CseAlifeDynamicObject>("cse_smart_cover")
            REGISTER_CSE_DYNAMIC_METHODS(CseSmartCover, CseDynamicWrapper<CseSmartCover>),
        class_<CseSmartZone, CseDynamicWrapper<CseSmartZone>, CseAlifeDynamicObject>("cse_alife_smart_zone")
            REGISTER_CSE_DYNAMIC_METHODS(CseSmartZone, CseDynamicWrapper<CseSmartZone>),
        class_<ScriptSchedulableObject>("ipure_schedulable_object"),
        class_<CseAlifeSchedulable, ScriptSchedulableObject>("cse_alife_schedulable"),
        class_<CseAlifeOnlineOfflineGroup, CseDynamicWrapper<CseAlifeOnlineOfflineGroup>, bases<CseAlifeDynamicObject, CseAlifeSchedulable>>("cse_alife_online_offline_group")
            REGISTER_CSE_DYNAMIC_METHODS(CseAlifeOnlineOfflineGroup, CseDynamicWrapper<CseAlifeOnlineOfflineGroup>)
            .def("commander_id", &CseAlifeOnlineOfflineGroup::commander_id)
            .def("npc_count", &CseAlifeOnlineOfflineGroup::npc_count)
            .def("register_member", &CseAlifeOnlineOfflineGroup::register_member, luabind::raw<1>())
            .def("unregister_member", &CseAlifeOnlineOfflineGroup::unregister_member, luabind::raw<1>())
            .def("squad_members", &CseAlifeOnlineOfflineGroup::squad_members, luabind::raw<1>())
            .def("add_location_type", &CseAlifeOnlineOfflineGroup::add_location_type)
            .def("clear_location_types", &CseAlifeOnlineOfflineGroup::clear_location_types)
            .def("_replace_members", &CseAlifeOnlineOfflineGroup::replace_members),
        class_<CseAlifeDynamicObjectVisual, CseDynamicWrapper<CseAlifeDynamicObjectVisual>, bases<CseAlifeDynamicObject, CseVisual>>("cse_alife_dynamic_object_visual")
            REGISTER_CSE_DYNAMIC_METHODS(CseAlifeDynamicObjectVisual, CseDynamicWrapper<CseAlifeDynamicObjectVisual>),
        class_<CseAlifeCreatureAbstract, CseDynamicWrapper<CseAlifeCreatureAbstract>, CseAlifeDynamicObjectVisual>("cse_alife_creature_abstract")
            REGISTER_CSE_DYNAMIC_METHODS(CseAlifeCreatureAbstract, CseDynamicWrapper<CseAlifeCreatureAbstract>)
            .def("health", &CseAlifeCreatureAbstract::health)
            .def("alive", &CseAlifeCreatureAbstract::alive)
            .def_readwrite("team", &CseAlifeCreatureAbstract::s_team)
            .def_readwrite("squad", &CseAlifeCreatureAbstract::s_squad)
            .def_readwrite("group", &CseAlifeCreatureAbstract::s_group)
            .def("g_team", &CseAlifeCreatureAbstract::g_team)
            .def("g_squad", &CseAlifeCreatureAbstract::g_squad)
            .def("g_group", &CseAlifeCreatureAbstract::g_group)
            .def("o_torso", &CseAlifeCreatureAbstract::o_torso),
        class_<ScriptMonsterBrain>("CALifeMonsterBrain")
            .def("can_choose_alife_tasks", &ScriptMonsterBrain::can_choose_alife_tasks)
            .def_readonly("independent_tasks", &ScriptMonsterBrain::independent_tasks),
        class_<CseAlifeMonsterAbstract, CseDynamicWrapper<CseAlifeMonsterAbstract>, bases<CseAlifeCreatureAbstract, CseAlifeSchedulable>>("cse_alife_monster_abstract")
            REGISTER_CSE_DYNAMIC_METHODS(CseAlifeMonsterAbstract, CseDynamicWrapper<CseAlifeMonsterAbstract>)
            .def("brain", &CseAlifeMonsterAbstract::brain)
            .def("on_death", &CseAlifeCreatureAbstract::on_death)
            .def_readwrite("group_id", &CseAlifeMonsterAbstract::group_id)
            .def_readwrite("m_smart_terrain_id", &CseAlifeMonsterAbstract::smart_id)
            .def("smart_terrain_id", &CseAlifeMonsterAbstract::smart_terrain_id)
            .def("clear_smart_terrain", &CseAlifeMonsterAbstract::clear_smart_terrain)
            .def("smart_terrain_task_activate", &CseAlifeMonsterAbstract::smart_terrain_task_activate)
            .def("smart_terrain_task_deactivate", &CseAlifeMonsterAbstract::smart_terrain_task_deactivate),
        class_<CseAlifeMonsterBase, CseDynamicWrapper<CseAlifeMonsterBase>, bases<CseAlifeMonsterAbstract, CsePhSkeleton>>("cse_alife_monster_base")
            REGISTER_CSE_DYNAMIC_METHODS(CseAlifeMonsterBase, CseDynamicWrapper<CseAlifeMonsterBase>),
        class_<CseHumanStalker, CseDynamicWrapper<CseHumanStalker>, bases<CseAlifeMonsterAbstract, CsePhSkeleton>>("cse_alife_human_stalker")
            REGISTER_CSE_DYNAMIC_METHODS(CseHumanStalker, CseDynamicWrapper<CseHumanStalker>),
        class_<CseAlifeTraderAbstract>("cse_alife_trader_abstract")
            .def("community", &CseAlifeTraderAbstract::community)
            .def("profile_name", &CseAlifeTraderAbstract::profile_name)
            .def("set_profile_name", &CseAlifeTraderAbstract::set_profile_name)
            .def("character_name", &CseAlifeTraderAbstract::character_name)
            .def("character_name_str", &CseAlifeTraderAbstract::character_name_str)
            .def("set_character_name", &CseAlifeTraderAbstract::set_character_name)
            .def("rank", &CseAlifeTraderAbstract::rank)
            .def("set_rank", &CseAlifeTraderAbstract::set_rank)
            .def("reputation", &CseAlifeTraderAbstract::reputation)
            .def("character_icon", &CseAlifeTraderAbstract::character_icon),
        class_<CseAlifeTrader, CseDynamicWrapper<CseAlifeTrader>, bases<CseAlifeDynamicObjectVisual, CseAlifeTraderAbstract>>("cse_alife_trader")
            REGISTER_CSE_DYNAMIC_METHODS(CseAlifeTrader, CseDynamicWrapper<CseAlifeTrader>),
        class_<CseAlifeCreatureActor, CseDynamicWrapper<CseAlifeCreatureActor>, bases<CseAlifeCreatureAbstract, CseAlifeTraderAbstract, CsePhSkeleton>>("cse_alife_creature_actor")
            REGISTER_CSE_DYNAMIC_METHODS(CseAlifeCreatureActor, CseDynamicWrapper<CseAlifeCreatureActor>),
        class_<CseAlifeInventoryItem>("cse_alife_inventory_item")
            .def("_clear_upgrades", &CseAlifeInventoryItem::clear_upgrades)
            .def("has_upgrade", &CseAlifeInventoryItem::has_upgrade)
            .def("add_upgrade", &CseAlifeInventoryItem::add_upgrade)
            .property("condition", &CseAlifeInventoryItem::get_condition, &CseAlifeInventoryItem::set_condition),
        class_<CseAlifeItem, CseDynamicWrapper<CseAlifeItem>, bases<CseAlifeDynamicObjectVisual, CseAlifeInventoryItem>>("cse_alife_item")
            REGISTER_CSE_DYNAMIC_METHODS(CseAlifeItem, CseDynamicWrapper<CseAlifeItem>)
            .def("bfUseful", &CseAlifeItem::bfUseful),
        class_<CseAlifeItemTorch, CseDynamicWrapper<CseAlifeItemTorch>, CseAlifeItem>("cse_alife_item_torch")
            REGISTER_CSE_DYNAMIC_METHODS(CseAlifeItemTorch, CseDynamicWrapper<CseAlifeItemTorch>),
        class_<CseAlifeItemAmmo, CseDynamicWrapper<CseAlifeItemAmmo>, CseAlifeItem>("cse_alife_item_ammo")
            REGISTER_CSE_DYNAMIC_METHODS(CseAlifeItemAmmo, CseDynamicWrapper<CseAlifeItemAmmo>)
            .def("_set_box", &CseAlifeItemAmmo::set_box)
            .def_readonly("a_elapsed", &CseAlifeItemAmmo::a_elapsed)
            .def_readonly("box_size", &CseAlifeItemAmmo::box_size),
        class_<CseAlifeItemPDA, CseDynamicWrapper<CseAlifeItemPDA>, CseAlifeItem>("cse_alife_item_pda")
            REGISTER_CSE_DYNAMIC_METHODS(CseAlifeItemPDA, CseDynamicWrapper<CseAlifeItemPDA>),
        class_<CseAlifeItemDetector, CseDynamicWrapper<CseAlifeItemDetector>, CseAlifeItem>("cse_alife_item_detector")
            REGISTER_CSE_DYNAMIC_METHODS(CseAlifeItemDetector, CseDynamicWrapper<CseAlifeItemDetector>),
        class_<CseAlifeItemBolt, CseDynamicWrapper<CseAlifeItemBolt>, CseAlifeItem>("cse_alife_item_bolt")
            REGISTER_CSE_DYNAMIC_METHODS(CseAlifeItemBolt, CseDynamicWrapper<CseAlifeItemBolt>),
        class_<CseAlifeItemGrenade, CseDynamicWrapper<CseAlifeItemGrenade>, CseAlifeItem>("cse_alife_item_grenade")
            REGISTER_CSE_DYNAMIC_METHODS(CseAlifeItemGrenade, CseDynamicWrapper<CseAlifeItemGrenade>),
        class_<CseAlifeItemExplosive, CseDynamicWrapper<CseAlifeItemExplosive>, CseAlifeItem>("cse_alife_item_explosive")
            REGISTER_CSE_DYNAMIC_METHODS(CseAlifeItemExplosive, CseDynamicWrapper<CseAlifeItemExplosive>),
        class_<CseAlifeItemCustomOutfit, CseDynamicWrapper<CseAlifeItemCustomOutfit>, CseAlifeItem>("cse_alife_item_custom_outfit")
            REGISTER_CSE_DYNAMIC_METHODS(CseAlifeItemCustomOutfit, CseDynamicWrapper<CseAlifeItemCustomOutfit>),
        class_<CseAlifeItemHelmet, CseDynamicWrapper<CseAlifeItemHelmet>, CseAlifeItem>("cse_alife_item_helmet")
            REGISTER_CSE_DYNAMIC_METHODS(CseAlifeItemHelmet, CseDynamicWrapper<CseAlifeItemHelmet>),
        class_<CseAlifeItemWeapon, CseDynamicWrapper<CseAlifeItemWeapon>, CseAlifeItem>("cse_alife_item_weapon")
            REGISTER_CSE_DYNAMIC_METHODS(CseAlifeItemWeapon, CseDynamicWrapper<CseAlifeItemWeapon>)
            .def("clone_addons", &CseAlifeItemWeapon::clone_addons)
            .def("set_ammo_elapsed", &CseAlifeItemWeapon::set_ammo_elapsed)
            .def("get_ammo_elapsed", &CseAlifeItemWeapon::get_ammo_elapsed)
            .def("_set_magazine", &CseAlifeItemWeapon::set_magazine)
            .def_readonly("ammo_type", &CseAlifeItemWeapon::ammo_type)
            .def_readonly("addon_flags", &CseAlifeItemWeapon::addon_flags)
            .def("get_ammo_magsize", &CseAlifeItemWeapon::get_ammo_magsize),
        class_<CseAlifeItemWeaponShotGun, CseDynamicWrapper<CseAlifeItemWeaponShotGun>, CseAlifeItemWeapon>("cse_alife_item_weapon_shotgun")
            REGISTER_CSE_DYNAMIC_METHODS(CseAlifeItemWeaponShotGun, CseDynamicWrapper<CseAlifeItemWeaponShotGun>),
        class_<CseAlifeItemWeaponAutoShotGun, CseDynamicWrapper<CseAlifeItemWeaponAutoShotGun>, CseAlifeItemWeapon>("cse_alife_item_weapon_auto_shotgun")
            REGISTER_CSE_DYNAMIC_METHODS(CseAlifeItemWeaponAutoShotGun, CseDynamicWrapper<CseAlifeItemWeaponAutoShotGun>),
        class_<CseAlifeItemWeaponMagazined, CseDynamicWrapper<CseAlifeItemWeaponMagazined>, CseAlifeItemWeapon>("cse_alife_item_weapon_magazined")
            REGISTER_CSE_DYNAMIC_METHODS(CseAlifeItemWeaponMagazined, CseDynamicWrapper<CseAlifeItemWeaponMagazined>),
        class_<CseAlifeItemWeaponMagazinedWGL, CseDynamicWrapper<CseAlifeItemWeaponMagazinedWGL>, CseAlifeItemWeaponMagazined>("cse_alife_item_weapon_magazined_w_gl")
            REGISTER_CSE_DYNAMIC_METHODS(CseAlifeItemWeaponMagazinedWGL, CseDynamicWrapper<CseAlifeItemWeaponMagazinedWGL>),
        class_<CseAlifeObjectPhysic, CseDynamicWrapper<CseAlifeObjectPhysic>, bases<CseAlifeDynamicObjectVisual, CsePhSkeleton>>("cse_alife_object_physic")
            REGISTER_CSE_DYNAMIC_METHODS(CseAlifeObjectPhysic, CseDynamicWrapper<CseAlifeObjectPhysic>)
            .def("set_yaw", &CseAlifeObjectPhysic::set_yaw),
        class_<CseAlifeObjectHangingLamp, CseDynamicWrapper<CseAlifeObjectHangingLamp>, bases<CseAlifeDynamicObjectVisual, CsePhSkeleton>>("cse_alife_object_hanging_lamp")
            REGISTER_CSE_DYNAMIC_METHODS(CseAlifeObjectHangingLamp, CseDynamicWrapper<CseAlifeObjectHangingLamp>),
        class_<CseAlifeInventoryBox, CseDynamicWrapper<CseAlifeInventoryBox>, CseAlifeDynamicObjectVisual>("cse_alife_inventory_box")
            REGISTER_CSE_DYNAMIC_METHODS(CseAlifeInventoryBox, CseDynamicWrapper<CseAlifeInventoryBox>),
        class_<CseAlifeMountedWeapon, CseDynamicWrapper<CseAlifeMountedWeapon>, CseAlifeDynamicObjectVisual>("cse_alife_mounted_weapon")
            REGISTER_CSE_DYNAMIC_METHODS(CseAlifeMountedWeapon, CseDynamicWrapper<CseAlifeMountedWeapon>)
    ];
    return 0;
}

#undef REGISTER_CSE_DYNAMIC_METHODS

extern "C" int xray_lua_register_entities(lua_State *L) {
    return lua_cpcall(L, register_entities, NULL);
}

int register_vector(lua_State *L)
{
    using namespace luabind;
    module(L)
    [
        class_<Point2>("vector2").def(constructor<>())
            .def_readwrite("x",&Point2::x).def_readwrite("y",&Point2::y)
            .def("set",&Point2::set,return_reference_to<1>()),
        class_<Rect>("Frect").def(constructor<>())
            .def_readwrite("x1",&Rect::x1).def_readwrite("y1",&Rect::y1)
            .def_readwrite("x2",&Rect::x2).def_readwrite("y2",&Rect::y2)
            .def("set",&Rect::set,return_reference_to<1>()),
        class_<XrayScriptVector>("vector")
#include "vector_exports.inc"
            .def_readwrite("x", &XrayScriptVector::x)
            .def_readwrite("y", &XrayScriptVector::y)
            .def_readwrite("z", &XrayScriptVector::z)
            .def(constructor<>())
            .def("set", static_cast<XrayScriptVector &(XrayScriptVector::*)(float, float, float)>(&XrayScriptVector::set), return_reference_to<1>())
            .def("set", static_cast<XrayScriptVector &(XrayScriptVector::*)(const XrayScriptVector &)>(&XrayScriptVector::set), return_reference_to<1>())
            .def("add", static_cast<XrayScriptVector &(XrayScriptVector::*)(float)>(&XrayScriptVector::add), return_reference_to<1>())
            .def("add", static_cast<XrayScriptVector &(XrayScriptVector::*)(float, float, float)>(&XrayScriptVector::add), return_reference_to<1>())
            .def("add", static_cast<XrayScriptVector &(XrayScriptVector::*)(const XrayScriptVector &)>(&XrayScriptVector::add), return_reference_to<1>())
            .def("add", static_cast<XrayScriptVector &(XrayScriptVector::*)(const XrayScriptVector &, const XrayScriptVector &)>(&XrayScriptVector::add), return_reference_to<1>())
            .def("sub", static_cast<XrayScriptVector &(XrayScriptVector::*)(float)>(&XrayScriptVector::sub), return_reference_to<1>())
            .def("sub", static_cast<XrayScriptVector &(XrayScriptVector::*)(float, float, float)>(&XrayScriptVector::sub), return_reference_to<1>())
            .def("sub", static_cast<XrayScriptVector &(XrayScriptVector::*)(const XrayScriptVector &)>(&XrayScriptVector::sub), return_reference_to<1>())
            .def("sub", static_cast<XrayScriptVector &(XrayScriptVector::*)(const XrayScriptVector &, const XrayScriptVector &)>(&XrayScriptVector::sub), return_reference_to<1>())
    ];
    return 0;
}

int open_xray_extensions(lua_State *L)
{
    open_additional_libs(L);

    luaopen_lfs(L);
    lua_pop(L, 1);

    luaopen_marshal(L);
    lua_pop(L, 1);

    static const luaL_Reg empty_module[] = {
        { NULL, NULL },
    };
    luaL_register(L, "lua_extensions", empty_module);
    lua_pop(L, 1);
    return 0;
}

int open_xray_luabind(lua_State *L)
{
    luabind::open(L);
    return 0;
}

} // namespace

extern "C" int xray_lua_open_extensions(lua_State *L)
{
    return lua_cpcall(L, open_xray_extensions, NULL);
}

extern "C" int xray_lua_open_luabind(lua_State *L)
{
    return lua_cpcall(L, open_xray_luabind, NULL);
}

static int setup_luabind_callbacks(lua_State *L)
{
    void *host = lua_touserdata(L, 1);
    lua_pushlightuserdata(L, &luabind_host_registry_key);
    lua_pushlightuserdata(L, host);
    lua_rawset(L, LUA_REGISTRYINDEX);
    lua_newtable(L);
    lua_pushlightuserdata(L, host);
    lua_pushcclosure(L, [](lua_State *state) -> int {
        const char *from = luaL_checkstring(state, 1);
        const char *to = luaL_checkstring(state, 2);
        void *userdata = lua_touserdata(state, lua_upvalueindex(1));
        lua_pushinteger(state, xray_rust_community_relation(userdata, from, to));
        return 1;
    }, 1);
    lua_setfield(L, -2, "community_relation");
    lua_pushlightuserdata(L, host);
    lua_pushcclosure(L, [](lua_State *state) -> int {
        const char *from = luaL_checkstring(state, 1);
        const char *to = luaL_checkstring(state, 2);
        const int value = luaL_checkint(state, 3);
        void *userdata = lua_touserdata(state, lua_upvalueindex(1));
        xray_rust_set_community_relation(userdata, from, to, value);
        return 0;
    }, 1);
    lua_setfield(L, -2, "set_community_relation");
    lua_setglobal(L, "relation_registry");
    luabind::set_error_callback(luabind_error_callback);
    luabind::set_error_callback_not_crash(luabind_error_callback_not_crash);
    luabind::set_cast_failed_callback(luabind_cast_failed_callback);
    luabind::set_pcall_callback(luabind_pcall_callback);
    lua_atpanic(L, lua_panic_callback);
    return 0;
}

extern "C" int xray_lua_setup_callbacks(lua_State *L, void *host)
{
    return lua_cpcall(L, setup_luabind_callbacks, host);
}

extern "C" int xray_lua_register_ini(lua_State *L, void *host, void **proxy)
{
    ini_registration_context context = { host, NULL };
    int status = lua_cpcall(L, register_ini, &context);
    if (status == 0 && proxy)
        *proxy = context.proxy;
    else
        delete context.proxy;
    return status;
}

extern "C" int xray_lua_register_game_time(lua_State *L)
{
    return lua_cpcall(L, register_game_time, NULL);
}

extern "C" int xray_lua_register_vector(lua_State *L)
{
    return lua_cpcall(L, register_vector, NULL);
}

extern "C" int xray_lua_register_console(lua_State *L, void *host, void **proxy)
{
    console_registration_context context = { host, NULL };
    int status = lua_cpcall(L, register_console, &context);
    if (status == 0 && proxy)
        *proxy = context.proxy;
    else
        delete context.proxy;
    return status;
}

extern "C" void xray_lua_destroy_console(void *proxy)
{
    delete static_cast<XrayScriptConsole *>(proxy);
}

extern "C" int xray_lua_register_object_factory(lua_State *L, void *host, void **proxy)
{
    object_factory_registration_context context = { L, host, NULL };
    int status = lua_cpcall(L, register_object_factory, &context);
    if (status == 0 && proxy)
        *proxy = context.proxy;
    else
        delete context.proxy;
    return status;
}

extern "C" void xray_lua_destroy_object_factory(void *proxy)
{
    delete static_cast<XrayScriptObjectFactory *>(proxy);
}

extern "C" int xray_lua_register_script_clsids(
    lua_State *L,
    const char *const *names,
    const int *indices,
    size_t count)
{
    script_clsid_registration_context context = { names, indices, count };
    return lua_cpcall(L, register_script_clsids, &context);
}

extern "C" void xray_lua_destroy_ini(void *proxy)
{
    delete static_cast<XrayScriptIni *>(proxy);
}

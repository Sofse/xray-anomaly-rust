// Included after ScriptGameObjectBase. No pointers into ALife survive lua_cpcall.
extern "C" {
uint32_t xray_rust_vertex_id(void *, float, float, float);
void xray_rust_vertex_position(void *, uint32_t, float *);
bool xray_rust_accessible_position(void *, uint16_t, float, float, float);
bool xray_rust_accessible_vertex(void *, uint16_t, uint32_t);
uint32_t xray_rust_accessible_nearest(void *, uint16_t, float, float, float, float *);
void xray_rust_set_level_destination(void *, uint16_t, uint32_t);
}

static void *navigation_host(lua_State *L) {
    lua_pushlightuserdata(L, &luabind_host_registry_key);
    lua_rawget(L, LUA_REGISTRYINDEX);
    void *host = lua_touserdata(L, -1);
    lua_pop(L, 1);
    return host;
}

static uint32_t level_node_id(lua_State *L, const XrayScriptVector &p) {
    return xray_rust_vertex_id(navigation_host(L), p.x, p.y, p.z);
}

static bool valid_node_number(double n) {
    return n >= 0 && n < UINT32_MAX && static_cast<uint32_t>(n) == n;
}

static XrayScriptVector level_node_position(lua_State *L, double node) {
    float point[3] = {};
    if (valid_node_number(node))
        xray_rust_vertex_position(navigation_host(L), static_cast<uint32_t>(node), point);
    XrayScriptVector result;
    result.set(point[0], point[1], point[2]);
    return result;
}

static bool accessible_node(lua_State *L, ScriptGameObjectBase *self, double node) {
    if (!self->live) luaL_error(L, "accessible on retired level object");
    return valid_node_number(node) &&
        xray_rust_accessible_vertex(navigation_host(L), self->m_id, static_cast<uint32_t>(node));
}

static bool accessible_point(lua_State *L, ScriptGameObjectBase *self, const XrayScriptVector &p) {
    if (!self->live) luaL_error(L, "accessible on retired level object");
    return xray_rust_accessible_position(navigation_host(L), self->m_id, p.x, p.y, p.z);
}

static uint32_t accessible_nearest(lua_State *L, ScriptGameObjectBase *self,
                                   const XrayScriptVector &p, XrayScriptVector &result) {
    if (!self->live) luaL_error(L, "accessible_nearest on retired level object");
    float point[3] = {};
    auto node = xray_rust_accessible_nearest(navigation_host(L), self->m_id, p.x, p.y, p.z, point);
    if (node != UINT32_MAX) result.set(point[0], point[1], point[2]);
    return node;
}

static void set_level_destination(lua_State *L, ScriptGameObjectBase *self, double node) {
    if (!self->live) luaL_error(L, "set_dest_level_vertex_id on retired level object");
    if (valid_node_number(node))
        xray_rust_set_level_destination(navigation_host(L), self->m_id, static_cast<uint32_t>(node));
}

struct LevelLocation {
    float position[3];
    uint32_t vertex;
    uint16_t id, game;
    uint8_t factory, replaced, actor;
};
struct LevelBatch {
    const LevelLocation *entries;
    size_t count;
};

ScriptGameObjectBase *client_at_top(lua_State *L) {
    if (!lua_isuserdata(L, -1)) return nullptr;
    lua_pushvalue(L, -1);
    luabind::object obj(L);
    obj.set();
    return luabind::object_cast_nothrow<ScriptGameObjectBase *>(obj).value_or(nullptr);
}

int lookup_level_object(lua_State *L) {
    if (lua_isnoneornil(L, 1)) {
        lua_pushnil(L);
        return 1;
    }
    const auto number = luaL_checknumber(L, 1);
    if (!(number >= 0 && number < 65535) || number != static_cast<int>(number)) {
        lua_pushnil(L);
        return 1;
    }
    lua_getfield(L, LUA_REGISTRYINDEX, "xray.engine.client_objects");
    if (lua_istable(L, -1)) {
        lua_rawgeti(L, -1, static_cast<int>(number));
        auto *client = client_at_top(L);
        if (client && client->live && client->m_id == number) return 1;
    }
    lua_pushnil(L);
    return 1;
}

int publish_level_objects(lua_State *L) {
    auto &batch = *static_cast<const LevelBatch *>(lua_touserdata(L, 1));
    lua_getfield(L, LUA_REGISTRYINDEX, "xray.engine.client_objects");
    if (lua_isnil(L, -1)) {
        lua_pop(L, 1);
        lua_newtable(L);
        lua_pushvalue(L, -1);
        lua_setfield(L, LUA_REGISTRYINDEX, "xray.engine.client_objects");
    }
    const int clients = lua_gettop(L);
    const auto *end = batch.count ? batch.entries + batch.count : batch.entries;
    int actor = -1;
    lua_pushnil(L);
    while (lua_next(L, clients)) {
        auto *client = client_at_top(L);
        lua_pop(L, 1);
        if (!client || !client->live) continue;
        const auto id = client->m_id;
        const auto *row = !batch.count ? end : std::lower_bound(batch.entries, end, id,
            [](const LevelLocation &r, uint16_t key) { return r.id < key; });
        if (row == end || row->id != id || row->replaced || client->world_client == bool(row->factory)) {
            client->retire();
            if (client->world_client) {
                lua_pushnil(L);
                lua_rawseti(L, clients, id);
            }
        }
    }
    for (auto *row = batch.entries; row != end; ++row) {
        lua_rawgeti(L, clients, row->id);
        auto *client = client_at_top(L);
        lua_pop(L, 1);
        if (!client) {
            // Actor and inventory constructors belong to the existing Factory.
            if (row->factory) continue;
            ScriptGameObjectBase object;
            object.world_client = true;
            object.m_spawned = true;
            object.m_id = row->id;
            luabind::object value(L, object);
            value.pushvalue();
            client = client_at_top(L);
            lua_rawseti(L, clients, row->id);
        }
        if (!client || client->world_client == bool(row->factory)) continue;
        client->m_id = row->id;
        client->m_position.set(row->position[0], row->position[1], row->position[2]);
        client->m_level_vertex = row->vertex;
        client->m_game_vertex = row->game;
        client->live = true;
        if (row->actor) actor = row->id;
    }
    // Use the namespace loaded by Anomaly. Avoid triggering __index during teardown.
    lua_pushliteral(L, "db");
    lua_rawget(L, LUA_GLOBALSINDEX);
    if (lua_istable(L, -1)) {
        lua_pushliteral(L, "actor");
        if (actor >= 0) lua_rawgeti(L, clients, actor);
        else lua_pushnil(L);
        lua_rawset(L, -3);
    }
    return 0;
}

extern "C" int xray_lua_sync_level(lua_State *L, const LevelLocation *entries, size_t count) {
    LevelBatch batch{entries, count};
    return lua_cpcall(L, publish_level_objects, &batch);
}

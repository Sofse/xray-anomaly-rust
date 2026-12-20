local registry = debug.getregistry()
local host = registry["xray.engine.squad_host"]

registry["xray.engine.create_squad"] = function(section, x, y, z, level_vertex, game_vertex)
    local id, creator_ref, script_clsid = host.create(section, x, y, z, level_vertex, game_vertex)
    if not id then return nil end

    local servers = registry["xray.engine.server_objects"]
    if not servers then
        servers = {}
        registry["xray.engine.server_objects"] = servers
    end

    local group, started_registration
    local ok, err = pcall(function()
        assert(servers[id] == nil, "squad ID already present in the Lua registry")
        local creator = assert(registry["xray.factory.creators"][creator_ref], "missing squad creator")
        local object = assert(creator(section), "squad creator returned nil")
        group = assert(object:init(), "squad init returned nil")
        group:_set_state(id, 65535, script_clsid, string.format("%s%04d", section, id), x, y, z, 0, 0, 0)
        group:_set_location(false, level_vertex, game_vertex, 4294967295)
        servers[id] = group
        group:on_before_register()
        started_registration = true
        group:on_register()
        group:on_spawn()
    end)
    if not ok then
        if started_registration then pcall(function() group:on_unregister() end) end
        if group and servers[id] == group then servers[id] = nil end
        host.finish(id, false)
        error(err, 0)
    end
    host.finish(id, true)
    return group
end

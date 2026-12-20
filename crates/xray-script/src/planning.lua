local registry = debug.getregistry()
function game.get_game_time()
    local t=game.CTime()
    t:set(unpack(registry["xray.alife.clock"]))
    return t
end
function level.get_time_hours() return registry["xray.alife.clock"][4] end
function vector:distance_to_sqr(other)
    local x,y,z=self.x-other.x,self.y-other.y,self.z-other.z
    return x*x+y*y+z*z
end
function vector:distance_to(other) return math.sqrt(self:distance_to_sqr(other)) end
local graph = {}
local vertex = {}
vertex.__index = vertex
function vertex:level_id() return self.level end
function vertex:game_point() return vector():set(self.x,self.y,self.z) end
function graph:vertex(id) return assert(self[id], "unmapped game vertex "..tostring(id)) end
function game_graph() return graph end
function CALifeSmartTerrainTask(gvid,lvid)
    graph:vertex(gvid)
    return {game_vertex_id=gvid,level_vertex_id=lvid}
end

local bridge = {smarts={},members={}}
function bridge.close()
    bridge.end_resources()
    local servers=registry["xray.engine.server_objects"]
    for id,obj in pairs(bridge.smarts) do
        obj:on_unregister()
        simulation_objects.available_by_id[id]=nil
        if servers[id]==obj then servers[id]=nil end
    end
    for id,obj in pairs(bridge.members) do
        if servers[id]==obj then servers[id]=nil end
    end
    registry["xray.alife.planning"]=nil
    registry["xray.alife.info"]=nil
end
function bridge.member(id,group)
    local obj=assert(alife():object(id))
    bridge.members[id]=obj
    obj.group_id=group
end
registry["xray.alife.planning"] = bridge
function bridge.vertex(id,level,x,y,z)
    graph[id] = setmetatable({level=level,x=x,y=y,z=z},vertex)
end
function bridge.register(id,cfg)
    local obj = assert(alife():object(id))
    local ini = ini_file(cfg)
    local section = "smart_terrain"
    obj.ini, obj.fname = ini, cfg
    obj.max_population = tonumber(xr_logic.pick_section_from_condlist(nil,nil,ini:r_string_to_condlist(section,"max_population")) or 0)
    obj.squad_id = ini:r_float_ex(section,"squad_id") or 0
    obj.arrive_dist = ini:r_float_ex(section,"arrive_dist") or 50
    obj.respawn_only_smart = ini:r_bool_ex(section,"respawn_only_smart",false)
    obj.default_faction = ini:r_string_ex(section,"default_faction")
    obj.faction_controlled = ini:r_string_ex(section,"faction_controlled")
    obj:on_before_register()
    bridge.smarts[id]=obj
    -- The planning part of se_smart_terrain:on_register. Leave local job
    -- creation deferred, like a terrain whose gulag is not loaded yet.
    cse_alife_smart_zone.on_register(obj)
    db.add_smart_terrain(obj)
    SendScriptCallback("server_entity_on_register",obj,"se_smart_terrain")
    obj.smart_alife_task = CALifeSmartTerrainTask(obj.m_game_vertex_id,obj.m_level_vertex_id)
    simulation_objects.register(obj)
    SIMBOARD:init_smart(obj)
end
function bridge.release(group)
    local old = group.smart_id and SIMBOARD.smarts[group.smart_id]
    if old then
        for member in group:squad_members() do
            if old.smrt.npc_to_register then old.smrt.npc_to_register[member.id]=nil end
        end
        SIMBOARD:assign_squad_to_smart(group,nil)
    end
    group.assigned_target_id,group.current_target_id,group.current_action=nil,nil,nil
end
function bridge.plan(id,restore)
    local group = assert(alife():object(id))
    assert(group:npc_count()>0 and not group:get_script_target(),"expected generic populated squad")
    local old = group.smart_id
    if restore then
        local target = assert(simulation_objects.get_server_entity(restore))
        assert(simulation_objects.available_by_id[restore] and target:target_precondition(group),"saved target unavailable")
        target:on_reach_target(group)
        group.assigned_target_id,group.current_action=restore,0
        for member in group:squad_members() do SIMBOARD:setup_squad_and_group(member.object) end
    else
        group:generic_update()
    end
    local target = assert(group.assigned_target_id,"no eligible simulation target")
    local entry = assert(SIMBOARD.smarts[target])
    assert(group.smart_id==target and entry.squads[id] and entry.population<=entry.smrt.max_population)
    if old and old~=target then
        local pending=SIMBOARD.smarts[old].smrt.npc_to_register
        if pending then for m in group:squad_members() do pending[m.id]=nil end end
    end
    for m in group:squad_members() do
        -- Local job assignment is deferred but the group reservation is live.
        m.object.m_smart_terrain_id=target
    end
    local task=assert(group:get_current_task())
    assert(task.game_vertex_id==entry.smrt.m_game_vertex_id and task.level_vertex_id==entry.smrt.m_level_vertex_id)
    registry["xray.alife.result"]=string.format("%d %d %d %d",target,task.game_vertex_id,task.level_vertex_id,group.current_action)
end
function bridge.detach(id,member,last)
    local group=alife():object(id)
    local old=group.smart_id and SIMBOARD.smarts[group.smart_id]
    local npc=alife():object(member)
    if old and old.smrt.npc_to_register then old.smrt.npc_to_register[member]=nil end
    if npc then
        npc.group_id=65535
        if old then old.smrt:unregister_npc(npc) end
    end
    if last then bridge.release(group) end
end

-- xr_effects and surge_manager construct asset handles during module load.
-- Keep these VFS-backed resources scoped to the ALife session.
bridge.particles={}
local prior_particle, prior_sound=rawget(_G,"particles_object"),rawget(_G,"sound_object")
function bridge.end_resources()
    particles_object,sound_object=prior_particle,prior_sound
    bridge.particles=nil
end
function particles_object(name)
    return {name=name,kind=assert(bridge.particles[name],"missing particle "..name)}
end
function sound_object(name)
    local data=assert(xray_vfs_read("sounds/"..name..".ogg"),"missing sound "..name)
    assert(data:sub(1,4)=="OggS","invalid sound "..name)
    return {name=name,data=data}
end

-- Stock non-Warfare section rules from sim_squad_scripted:create_npc.
-- Keep repeated names in the random pool as they affect selection probability.
function bridge.profiles(section)
    local members=parse_names(ini_sys:r_string_ex(section,"npc") or "")
    local random=parse_names(ini_sys:r_string_ex(section,"npc_random") or "")
    if #random>0 then
        local bounds=str_explode(ini_sys:r_string_ex(section,"npc_in_squad") or "1,2",",")
        local minimum=assert(tonumber(bounds[1]))
        local count=math.random(minimum,tonumber(bounds[2]) or minimum)
        for i=#members+1,count do members[i]=random[math.random(#random)] end
    end
    assert(#members>0,"empty squad section "..section)
    registry["xray.alife.result"]=table.concat(members," ")
end

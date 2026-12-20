local registry = debug.getregistry()
-- MonsterSpace enums used by the installed state_lib and movement schemes.
move=move or {walk=0,run=1,stand=2,crouch=0,standing=1}
anim=anim or {danger=0,free=1,panic=2}
look=look or {cur_dir=0,fire_point=10}
CSightParams=CSightParams or {eSightTypeAnimationDirection=11}
function game.get_game_time()
    local t=game.CTime()
    t:set(unpack(registry["xray.alife.clock"]))
    return t
end
function level.get_start_time()
    local day,month,year=ini_sys:r_string_ex("alife","start_date"):match("(%d+)%.(%d+)%.(%d+)")
    local hour,minute,second=ini_sys:r_string_ex("alife","start_time"):match("(%d+):(%d+):(%d+)")
    local start=game.CTime()
    start:set(tonumber(year),tonumber(month),tonumber(day),tonumber(hour),tonumber(minute),tonumber(second),0)
    return start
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
function graph:valid_vertex_id(id) return self[id]~=nil end
local bridge = {smarts={},members={},monsters={},paths={},covers={}}
local route={}
route.__index=route
function route:count() return #self end
function route:game_vertex_id(i) return self[i+1][1] end
function route:level_vertex_id(i) return self[i+1][2] end
local flags={}
flags.__index=flags
function flags:get() return self.value end
function flags:equal(other) return self.value==other:get() end
function route:flags(i) return setmetatable({value=self[i+1][3]},flags) end
function route:name(i) return self[i+1][4] end
function route:point(i)
    local pt=self[i+1]
    return vector():set(pt[5],pt[6],pt[7])
end
function level.patrol_path_exists(name) return bridge.paths[name]~=nil end
function patrol(name) return setmetatable(assert(bridge.paths[name],name),route) end
local task={}
task.__index=task
function task:game_vertex_id() return self.gvid end
function task:level_vertex_id() return self.lvid end
function task:position() return self.pos end
function CALifeSmartTerrainTask(gvid,lvid,pos)
    local path
    if type(gvid)=="string" then
        path=gvid
        local p=patrol(path)
        gvid,lvid,pos=p:game_vertex_id(0),p:level_vertex_id(0),p:point(0)
    end
    graph:vertex(gvid)
    return setmetatable({gvid=gvid,lvid=lvid,pos=pos,path=path},task)
end
function bridge.cover(id,description)
    local obj=assert(alife():object(id))
    obj.description=function() return description end
    obj:on_before_register()
    obj:on_register()
    bridge.covers[id]=obj
end
function bridge.job(smart,id,prior)
    registry["xray.alife.result"]=""
    local obj=assert(alife():object(id))
    local zone=assert(bridge.smarts[smart])
    if not zone.ltx then
        zone.is_on_actor_level=true
        zone:load_jobs()
    end
    if zone.npc_to_register then zone.npc_to_register[id]=nil end
    zone.arriving_npc[id]=nil
    local info=zone.npc_info[id]
    if not info then
        info=assert(zone:fill_npc_info(obj))
        zone.npc_info[id]=info
        if prior~="" and not zone.npc_by_job_section[prior] then
            local jobs=info.stype==1 and zone.monster_jobs or zone.stalker_jobs
            for _,job in ipairs(jobs) do
                if job.section==prior then
                    info.job=job
                    zone.npc_by_job_section[prior]=id
                    break
                end
            end
        end
    end
    zone:select_npc_job(info,true)
    local job=zone:getJob(id)
    if job then
        assert(zone.npc_by_job_section[job.section]==id)
        registry["xray.alife.result"]=job.section.." "..(job.alife_task and job.alife_task.path or "")
    end
end
-- Generated mob_home jobs use the terrain level vertex as their centre.
function bridge.home(smart,id)
    registry["xray.alife.result"]=""
    local zone=assert(bridge.smarts[smart])
    local job=assert(zone:getJob(id))
    local ini=job.ltx or zone.ltx
    local active=ini:r_string_ex(job.section,"active")
    if not active or not active:match("^mob_home@") or not ini:r_bool_ex(active,"gulag_point",false) then return end
    -- mob_home:reset_scheme normalises invalid radius ordering.
    local inner=ini:r_float_ex(active,"home_min_radius") or 10
    local mid=ini:r_float_ex(active,"home_mid_radius") or 25
    local outer=ini:r_float_ex(active,"home_max_radius") or 70
    if mid<=inner then mid=inner+5 end
    if outer<=mid then outer=mid+5 end
    registry["xray.alife.result"]=table.concat({inner,mid,outer}," ")
end
-- xr_animpoint:calculate_position resolves the active section against the
-- registered server cover. Keep the chosen seat across planner ticks.
function bridge.animpoint(smart,id,saved)
    registry["xray.alife.result"]=""
    local zone=assert(bridge.smarts[smart])
    local job=assert(zone:getJob(id))
    local ini=job.ltx or zone.ltx
    local active=ini:r_string_ex(job.section,"active")
    if not active or not active:match("^animpoint@") then return end
    local name=ini:r_string_ex(active,"cover_name")
    local cover=name and se_smart_cover.registered_smartcovers[name]
    if not cover or not state_lib or not state_mgr_animstate_list_animpoint then return end
    local state=cover:description()
    local function seat(s) return s=="animpoint_sit" or s=="animpoint_sit_ass" or s=="animpoint_sit_knee" end
    if seat(state) then
        if seat(saved) then state=saved
        else
            local r=math.random(1,100)
            state=r>66 and "animpoint_sit_ass" or r>33 and "animpoint_sit_knee" or "animpoint_sit"
        end
    end
    local explicit=ini:r_string_ex(active,"avail_animations")
    if explicit then state=explicit end
    local def=state_lib.states[state]
    if not def or not def.animstate then return end
    bridge.animstates=bridge.animstates or state_mgr_animstate_list_animpoint.add_animation_list()
    local entry=bridge.animstates[def.animstate]
    local idle=entry and entry.idle and entry.idle[0]
    if type(idle)~="string" then return end
    local into=entry.into and entry.into[0]
    local first=type(into)=="table" and into[1] or nil
    local out=entry.out and entry.out[0]
    local last=type(out)=="table" and out[1] or nil
    registry["xray.alife.result"]=table.concat({cover.id,state,idle,def.weapon,
        type(first)=="string" and first or "-",type(last)=="string" and last or "-"}," ")
end
-- Match move_mgr:waypoint_callback. Walk and look indices are zero-based.
function bridge.post_look(smart,id,point,saved)
    registry["xray.alife.result"]=""
    local zone=assert(bridge.smarts[smart])
    local job=assert(zone:getJob(id))
    local walk=job.alife_task and job.alife_task.path
    if not walk then return end
    local route=patrol(walk)
    if point>=route:count() then return end
    if not saved and point~=route:count()-1 then
        local probability=utils_obj.path_parse_waypoints(walk)[point].p
        if not probability or tonumber(probability)<math.random(1,100) then return end
    end
    local ini=job.ltx or zone.ltx
    local active=ini:r_string_ex(job.section,"active")
    local suffix=active and ini:r_string_ex(active,"path_look")
    if not suffix then
        if route:count()>1 then registry["xray.alife.result"]="0 other 10000 -" end
        return
    end
    local prefix=gulag_general.get_job_prefix_name(job) or (zone:name().."_")
    local name=(prefix=="nil" and "" or prefix)..suffix
    if not level.patrol_path_exists(name) then return end
    local look=patrol(name)
    local flag=route:flags(point)
    local info=utils_obj.path_parse_waypoints(name)
    local index
    if flag:get()==0 then
        index=0
    elseif saved and saved>=0 and saved<look:count() and look:flags(saved):equal(flag) then
        index=saved
    else
        index=move_mgr.choose_look_point(look,info,flag)
    end
    if index then
        local state=ini:r_string_ex(active,"def_state_standing") or "guard"
        if flag:get()~=0 and info[index].a then
            state=xr_logic.pick_section_from_condlist(db.actor,alife():object(id),info[index].a) or state
        end
        local def=state_lib and state_lib.states[state]
        local posture="other"
        if def and def.mental==anim.free and def.bodystate==move.standing and def.movement==move.stand then
            if def.weapon=="unstrapped" or def.weapon=="strapped" or def.weapon=="none" then
                posture=def.weapon
            end
        end
        -- move_mgr:waypoint_callback uses milliseconds and '*' disables the timeout.
        local wait=10000
        if flag:get()~=0 and info[index].t then
            local t=info[index].t
            wait=t=="*" and -1 or math.max(0,tonumber(t) or 0)
        end
        registry["xray.alife.result"]=index.." "..posture.." "..wait.." "..name
    end
end
function bridge.stalker(id,community,profile,name,rank,reputation)
    local obj=assert(alife():object(id))
    obj.community=function() return community end
    obj.profile_name=function() return profile end
    obj.character_name_str=function() return name end
    obj.rank=function() return rank end
    obj.reputation=function() return reputation end
end
-- Invoke the installed se_stalker_on_spawn handler only for new members.
-- Keep its packet writes pending until Rust can register the owner's items.
function bridge.loadout(id,visual)
    local npc=assert(alife():object(id))
    local mod=xrs_rnd_npc_loadout
    if not bridge.loadouts_ready then
        mod.init_settings()
        bridge.loadouts_ready=true
    end
    local items={}
    local function create(section,owner)
        assert(owner==npc and not section:find("%s"), "invalid stalker item")
        local item={section=section,ammo_type=0,addon_flags=0}
        items[#items+1]=item
        return item
    end
    local packets={}
    function packets.get_stalker_data(owner)
        assert(owner==npc)
        return {visual_name=visual}
    end
    function packets.get_weapon_data(item)
        return {ammo_type=item.ammo_type,addon_flags=item.addon_flags}
    end
    function packets.set_weapon_data(data,item)
        item.ammo_type=data.ammo_type
        item.addon_flags=data.addon_flags
    end
    local old_create,old_packets=rawget(mod,"alife_create_item"),rawget(mod,"utils_stpk")
    rawset(mod,"alife_create_item",create)
    rawset(mod,"utils_stpk",packets)
    local ok,err=pcall(mod.on_creation,npc)
    rawset(mod,"utils_stpk",old_packets)
    rawset(mod,"alife_create_item",old_create)
    if not ok then error(err) end
    local rows={}
    for i,item in ipairs(items) do
        rows[i]=string.format("%s %d %d",item.section,item.ammo_type,item.addon_flags)
    end
    registry["xray.alife.result"]=table.concat(rows,"\n")
end
function bridge.monster(id)
    local obj=assert(alife():object(id))
    if bridge.monsters[id]==obj then return end
    obj:on_before_register()
    obj:on_register()
    bridge.monsters[id]=obj
end
function bridge.unregister_member(id)
    local obj=bridge.monsters[id]
    if obj then
        obj:on_unregister()
        bridge.monsters[id]=nil
    end
    bridge.members[id]=nil
end
function bridge.close()
    SIMBOARD.start_position_filled=nil
    bridge.end_resources()
    local servers=registry["xray.engine.server_objects"]
    for id,obj in pairs(bridge.covers) do
        obj:on_unregister()
        if servers[id]==obj then servers[id]=nil end
    end
    for _,obj in pairs(bridge.monsters) do obj:on_unregister() end
    for id,obj in pairs(bridge.smarts) do
        obj:on_unregister()
        if obj.ltx and db.dynamic_ltx[obj:name()]==obj.ltx then db.dynamic_ltx[obj:name()]=nil end
        simulation_objects.available_by_id[id]=nil
        if servers[id]==obj then servers[id]=nil end
    end
    for id,obj in pairs(bridge.members) do
        if servers[id]==obj then servers[id]=nil end
    end
    registry["xray.alife.planning"]=nil
    registry["xray.alife.info"]=nil
    registry["xray.alife.level_names"]=nil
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
    -- Local jobs are loaded when the first stalker arrives.
    cse_alife_smart_zone.on_register(obj)
    db.add_smart_terrain(obj)
    SendScriptCallback("server_entity_on_register",obj,"se_smart_terrain")
    obj.smart_alife_task = CALifeSmartTerrainTask(obj.m_game_vertex_id,obj.m_level_vertex_id,obj.position)
    simulation_objects.register(obj)
    SIMBOARD:init_smart(obj)
end
function bridge.release(group)
    local old = group.smart_id and SIMBOARD.smarts[group.smart_id]
    if old then
        for member in group:squad_members() do
            old.smrt:clear_job(member.id,true)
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
    local target = group.assigned_target_id
    if not target then
        registry["xray.alife.result"]="waiting"
        return
    end
    local entry = assert(SIMBOARD.smarts[target])
    assert(group.smart_id==target and entry.squads[id] and entry.population<=entry.smrt.max_population)
    if old and old~=target then
        local pending=SIMBOARD.smarts[old].smrt.npc_to_register
        if pending then for m in group:squad_members() do pending[m.id]=nil end end
    end
    for m in group:squad_members() do
        if old and (old~=target or group.current_action~=1) then
            SIMBOARD.smarts[old].smrt:clear_job(m.id,true)
        end
        m.object.m_smart_terrain_id=target
    end
    local task=assert(group:get_current_task())
    -- Once settled, the commander may already have an individual task.
    if group.current_action==1 then task=entry.smrt:get_alife_task() end
    assert(task:game_vertex_id()==entry.smrt.m_game_vertex_id and task:level_vertex_id()==entry.smrt.m_level_vertex_id)
    registry["xray.alife.result"]=string.format("%d %d %d %d",target,task:game_vertex_id(),task:level_vertex_id(),group.current_action)
end
-- Resume a completed arrival without running another selection or
-- testing the current distance of a patrolling commander.
function bridge.resume_stay(id,target)
    local group=assert(alife():object(id))
    local zone=assert(bridge.smarts[target])
    assert(group.assigned_target_id==target and group.smart_id==target)
    zone:on_after_reach(group)
    group.current_action=1
    group.stay_time=game.get_game_time()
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

-- The stock board enumerates simulation.ltx and applies the player's population
-- factors. Collect the requests first, then construct the objects outside the
-- INI iterator so registration callbacks cannot re-enter it.
local function supported(section)
    return ini_sys:r_bool_ex(section,"common")
        and ini_sys:r_string_ex(section,"class")=="ON_OFF_S"
        and not ini_sys:r_string_ex(section,"target_smart")
end

function bridge.initial(outside)
    local requests={}
    local function enqueue(_,smart,section)
        if smart.id and supported(section) then
            requests[#requests+1]=smart.id.." "..section
        end
    end
    local board=sim_board.simulation_board()
    for name,obj in pairs(SIMBOARD.smarts_by_names) do outside[name]=obj end
    board.smarts_by_names=outside
    board.create_squad=enqueue
    board:fill_start_position()
    registry["xray.alife.result"]=table.concat(requests,"\n")
end

function bridge.created(id,origin)
    local group=assert(alife():object(id))
    local smart=assert(bridge.smarts[origin])
    SIMBOARD:assign_squad_to_smart(group,origin)
    for m in group:squad_members() do
        SIMBOARD:setup_squad_and_group(m.object)
        SendScriptCallback("squad_on_npc_creation",group,m.object,smart)
    end
end

-- Bind the common squad entries of each terrain's respawn table. The Lua
-- terrain evaluates the condlists, radius, cooldown and population factors.
function bridge.prepare_population()
    SIMBOARD.start_position_filled=true
    for _,smart in pairs(bridge.smarts) do
        local ini=smart.ini
        local params=ini:r_string_ex("smart_terrain","respawn_params")
        smart.is_on_actor_level=true
        smart.respawn_idle=ini:r_float_ex("smart_terrain","respawn_idle") or 43200
        smart.respawn_radius=ini:r_float_ex("smart_terrain","respawn_radius") or 150
        if params and not smart.faction_controlled and ini:section_exist(params) then
            for i=0,ini:line_count(params)-1 do
                local _,key=ini:r_line(params,i,"","")
                local squads=parse_names(ini:r_string_ex(key,"spawn_squads") or "")
                local count=ini:r_string_to_condlist(key,"spawn_num")
                local eligible=count and #squads>0
                for _,section in ipairs(squads) do
                    if not supported(section) then eligible=false end
                end
                if eligible then
                    smart.respawn_params=smart.respawn_params or {}
                    smart.already_spawned=smart.already_spawned or {}
                    smart.respawn_params[key]={num=count,squads=squads}
                    smart.already_spawned[key]={num=0}
                end
            end
        end
    end
end

-- Suspend the original try_respawn at its factory call. Rust allocates a real
-- squad and resumes the script with its server object before counters change.
function bridge.respawn(x,y,z,created)
    if not created then
        local actor=vector():set(x,y,z)
        bridge.respawning=coroutine.create(function()
            for id,smart in pairs(bridge.smarts) do
                if smart.respawn_params and SIMBOARD.smarts[id].population<smart.max_population then
                    smart.dist_to_actor=actor:distance_to(smart.position)
                    smart:try_respawn()
                end
            end
        end)
    end
    local board=SIMBOARD
    local create=board.create_squad
    board.create_squad=function(_,smart,section)
        if supported(section) then return coroutine.yield(smart.id,section) end
    end
    local obj=created and alife():object(created)
    local ok,id,section=coroutine.resume(bridge.respawning,obj)
    board.create_squad=create
    if not ok then error(id) end
    if not id then bridge.respawning=nil end
    registry["xray.alife.result"]=id and (id.." "..section) or ""
end

-- CP01 is data only. Keep absolute game dates so time spent outside the
-- active level counts toward both the terrain cooldown and the squad stay.
local function stamp(t)
    return t and table.concat({t:get()},",") or "-"
end
local function read_stamp(value)
    local y,m,d,h,n,s,ms=value:match("^(%d+),(%d+),(%d+),(%d+),(%d+),(%d+),(%d+)$")
    if not y then return end
    y,m,d,h,n,s,ms=tonumber(y),tonumber(m),tonumber(d),tonumber(h),tonumber(n),tonumber(s),tonumber(ms)
    if y<1 or y>9999 or m<1 or m>12 or d<1 or d>31 or h>23 or n>59 or s>59 or ms>999 then return end
    local t=game.CTime()
    t:set(y,m,d,h,n,s,ms)
    return t
end
function bridge.snapshot(ids)
    local lines={}
    for id,smart in pairs(bridge.smarts) do
        if smart.last_respawn_update then
            lines[#lines+1]="T "..id.." "..stamp(smart.last_respawn_update)
        end
    end
    for _,id in ipairs(ids) do
        local g=assert(alife():object(id))
        lines[#lines+1]=table.concat({"G",id,g.respawn_point_id or 0,
            g.respawn_point_prop_section or "-",g.idle_time,stamp(g.stay_time)}," ")
    end
    table.sort(lines)
    registry["xray.alife.result"]=table.concat(lines,"\n")
end
function bridge.restore_population(data,ids)
    local pending={}
    for _,id in ipairs(ids) do pending[id]=true end
    for line in data:gmatch("[^\n]+") do
        local terrain,date=line:match("^T (%d+) ([%d,]+)$")
        local smart=bridge.smarts[tonumber(terrain)]
        if smart then smart.last_respawn_update=read_stamp(date) end
        local id,origin,key,idle,stay=line:match("^G (%d+) (%d+) ([%w_@%-]+) ([%d.]+) ([%d,%-]+)$")
        id,idle=tonumber(id),tonumber(idle)
        if pending[id] and idle and idle<math.huge then
            pending[id]=nil
            local g=assert(alife():object(id))
            g.idle_time=idle
            g.stay_time=read_stamp(stay) or g.stay_time
            local source=bridge.smarts[tonumber(origin)]
            local counter=source and source.already_spawned and source.already_spawned[key]
            if counter then
                g.respawn_point_id,g.respawn_point_prop_section=source.id,key
                counter.num=counter.num+1
            end
        end
    end
end

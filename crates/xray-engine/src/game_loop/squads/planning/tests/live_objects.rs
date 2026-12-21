use super::*;
use crate::alife_manager::EntityRole;

fn check(rt: &mut EngineRuntime, id: u16, label: &str) {
    let entity = &rt.alife.as_ref().unwrap().entities[&id];
    let [x, y, z] = entity.position;
    let node = entity.level_vertex_id;
    let game = entity.game_vertex_id;
    assert!(
        rt.world
            .as_ref()
            .unwrap()
            .level_ai
            .as_ref()
            .unwrap()
            .vertex_position(node)
            .is_some()
    );
    eprintln!(
        "{label} {id} {:?} online={} at {x},{y},{z} vertex={node} graph={}",
        entity.role, entity.online, entity.game_vertex_id
    );
    rt.execute_script(
        format!(
            r#"
        local o=assert(level.object_by_id({id}), "{label}")
        assert(o:id()=={id})
        assert(o:level_vertex_id()=={node} and o:game_vertex_id()=={game})
        local p=o:position()
        assert(p:distance_to(vector():set({x},{y},{z}))<0.00001)
        p.x=p.x+100
        assert(o:position().x~=p.x)
        assert(rawequal(o,level.object_by_id({id})))
        collectgarbage("collect")
        assert(rawequal(o,level.object_by_id({id})))
    "#
        )
        .as_bytes(),
        "@live_check",
    )
    .unwrap();
}

fn check_restricted_target(rt: &mut EngineRuntime, stalker: u16) {
    use xray_formats::scop::ScopAlifePayload;
    let sim = rt.alife.as_mut().unwrap();
    let ai = rt.world.as_ref().unwrap().level_ai.as_ref().unwrap();
    // Use a live Cordon zone as a personal exclusion for this NPC alone.
    let (zone, blocked) = sim
        .spatial_zones()
        .find_map(|zone| {
            let entity = &sim.entities[&zone.id];
            let node = ai.find_vertex_by_position(entity.position)?;
            let center = ai.vertex_position(node)?;
            (zone.contains_point(center)
                && sim.script_accessible(stalker, ai, xray_script::LevelTarget::Vertex(node)))
            .then_some((zone.id, node))
        })
        .expect("online restrictor with an AI cell inside");
    let ScopAlifePayload::Stalker(state) = &mut sim
        .entities
        .get_mut(&stalker)
        .unwrap()
        .source_scop
        .as_mut()
        .unwrap()
        .payload
    else {
        panic!()
    };
    state
        .human
        .monster
        .creature
        .dynamic_in_restrictions
        .push(zone);
    rt.execute_script(
        format!(
            r#"
        local npc = assert(level.object_by_id({stalker}))
        local forbidden = level.vertex_position({blocked})
        assert(not npc:accessible({blocked}) and not npc:accessible(forbidden))
        local node, p = npc:accessible_nearest(forbidden,vector())
        assert(node ~= 4294967295 and npc:accessible(node) and npc:accessible(p))
        assert(level.vertex_id(p) == node)
        assert(utils_obj.send_to_nearest_accessible_vertex(npc, {blocked}) == node)
    "#
        )
        .as_bytes(),
        "@restricted_navigation",
    )
    .unwrap();
    let sim = rt.alife.as_mut().unwrap();
    let ScopAlifePayload::Stalker(state) = &mut sim
        .entities
        .get_mut(&stalker)
        .unwrap()
        .source_scop
        .as_mut()
        .unwrap()
        .payload
    else {
        panic!()
    };
    assert_eq!(
        state.human.monster.creature.dynamic_in_restrictions.pop(),
        Some(zone)
    );
}

fn check_lua_navigation(rt: &mut EngineRuntime, stalker: u16, actor: u16, mutant: u16) {
    let sim = rt.alife.as_ref().unwrap();
    let ai = rt.world.as_ref().unwrap().level_ai.as_ref().unwrap();
    let initial = sim.entities[&stalker].position;
    let settings = rt.inventory.item_settings.as_ref().unwrap();
    let speeds = settings
        .read_str(&sim.entities[&stalker].section, "movement_speeds")
        .unwrap();
    let speed = settings.read_f32(speeds, "free_stand_walk_forward", 0.);
    assert!(speed > 0.);
    let start = ai.find_vertex_by_position(initial).unwrap();
    // Select four consecutive traversable links on the installed graph.
    let mut nodes = vec![start];
    for _ in 0..4 {
        let next = ai.vertices[*nodes.last().unwrap() as usize]
            .links
            .into_iter()
            .find(|&n| {
                !nodes.contains(&n)
                    && sim.script_accessible(stalker, ai, xray_script::LevelTarget::Vertex(n))
            })
            .expect("Cordon route");
        nodes.push(next);
    }
    let goal = nodes[4];
    let endpoint = ai.vertex_position(goal).unwrap();
    let [x, y, z] = endpoint;
    rt.execute_script(format!(r#"
        local npc = assert(level.object_by_id({stalker}))
        local point = level.vertex_position({goal})
        assert(point:distance_to(vector():set({x},{y},{z})) < 0.0001)
        assert(level.vertex_id(point) == {goal})
        assert(utils_obj.valid_vertex(npc, {goal}) == {goal})
        assert(utils_obj.accessible(npc, point))
        assert(not level.object_by_id({actor}):accessible({goal}))
        assert(level.object_by_id({mutant}):accessible({goal}))
        assert(not npc:accessible(4294967295) and not npc:accessible(-1) and not npc:accessible(0.5))
        assert(utils_obj.send_to_nearest_accessible_vertex(npc, {goal}) == {goal})
        npc:set_dest_level_vertex_id(4294967295)
    "#).as_bytes(), "@stock_navigation").unwrap();
    let sim = rt.alife.as_mut().unwrap();
    assert_eq!(sim.entities[&stalker].position, initial);
    let ai = rt.world.as_ref().unwrap().level_ai.as_ref().unwrap();
    let mut previous = initial;
    let mut node = start;
    let mut links = 0;
    for _ in 0..100 {
        sim.step_online_squads(0.1, ai);
        let m = &sim.entities[&stalker];
        let [dx, dy, dz] = std::array::from_fn(|i| m.position[i] - previous[i]);
        assert!(dx.hypot(dy).hypot(dz) <= speed * 0.1 + 0.0001);
        if m.level_vertex_id != node {
            assert!(
                ai.vertices[node as usize]
                    .links
                    .contains(&m.level_vertex_id)
            );
            node = m.level_vertex_id;
            links += 1;
        }
        previous = m.position;
        if previous == endpoint {
            break;
        }
    }
    assert_eq!(previous, endpoint);
    assert_eq!(node, goal);
    assert!(links >= 2);
    check(rt, stalker, "Lua destination");
}

#[test]
#[ignore = "installed Anomaly 1.5.2 archives"]
fn stock_live_objects() {
    let (_overlay, vfs) =
        stock_overlay::StockOverlay::mount(std::env::var_os("XRAY_ANOMALY_ROOT").unwrap()).unwrap();
    let vfs = Arc::new(vfs);
    let mut rt = runtime(vfs.clone(), None, true);
    let sim = rt.alife.as_mut().unwrap();
    let actor = sim.host_actor_id.unwrap();
    let ai = rt.world.as_ref().unwrap().level_ai.as_ref().unwrap();
    for _ in 0..5 {
        sim.step(0.1);
        sim.step_online_squads(0.1, ai);
    }
    let member = |role: EntityRole| {
        rt.script_squads
            .values()
            .flat_map(|s| &s.members)
            .copied()
            .find(|id| sim.entities[id].online && sim.entities[id].role == role)
            .unwrap()
    };
    let stalker = member(EntityRole::Stalker);
    let mutant = member(EntityRole::Mutant);
    let group = rt
        .script_squads
        .iter()
        .find(|(_, s)| s.members.contains(&stalker))
        .unwrap()
        .0
        .to_owned();
    rt.sync_item_views().unwrap();
    check(&mut rt, actor, "actor");
    check(&mut rt, stalker, "stalker");
    check(&mut rt, mutant, "mutant");
    rt.scripts.load_anomaly_namespace("utils_obj").unwrap();
    rt.execute_script(format!(r#"
        assert(not level.object_by_id() and not level.object_by_id(nil))
        assert(not level.object_by_id(65535) and not level.object_by_id(-1))
        assert(not level.object_by_id(65536) and not level.object_by_id(1.5))
        assert(not level.object_by_id({group}))
        assert(rawequal(get_object_by_id({actor}),level.object_by_id({actor})))
        client_actor_ref = level.object_by_id({actor})
        client_npc=get_object_by_id({stalker})
        assert(rawequal(client_npc,level.object_by_id({stalker})))
        assert(rawequal(utils_obj.get_commander(client_npc),level.object_by_id(alife():object({group}):commander_id())))
        assert(distance_between(client_npc,level.object_by_id({mutant}))>=0)
    "#).as_bytes(),"@stock_lookup").unwrap();

    check_restricted_target(&mut rt, stalker);
    check_lua_navigation(&mut rt, stalker, actor, mutant);
    let id = rt.give_weapon_item("wpn_fort", 5, 0).unwrap();
    let uid = rt
        .inventory
        .items
        .iter()
        .find(|it| it.source_id == Some(i64::from(id)))
        .unwrap()
        .uid;
    check(&mut rt, id, "owned");
    rt.execute_script(
        format!("held=assert(level.object_by_id({id}))").as_bytes(),
        "@hold",
    )
    .unwrap();
    assert!(rt.drop_inventory_item(uid).unwrap());
    check(&mut rt, id, "world");
    rt.execute_script(
        format!("assert(rawequal(held,level.object_by_id({id})))").as_bytes(),
        "@drop",
    )
    .unwrap();
    rt.alife.as_mut().unwrap().remove_entity(id).unwrap();
    rt.sync_item_views().unwrap();
    rt.execute_script(
        format!(
            "assert(not level.object_by_id({id}) and not pcall(function() held:position() end))"
        )
        .as_bytes(),
        "@removed",
    )
    .unwrap();

    // Hold the original references, so updating only the lookup table would fail.
    let ids = rt
        .script_squads
        .values()
        .flat_map(|group| &group.members)
        .map(u16::to_string)
        .collect::<Vec<_>>()
        .join(",");
    rt.execute_script(format!(
        "moving_refs={{}}; for _,id in ipairs({{{ids}}}) do moving_refs[id]=level.object_by_id(id) end"
    ).as_bytes(),"@retain_members").unwrap();
    let sim = rt.alife.as_mut().unwrap();
    let starts = sim
        .entities
        .values()
        .filter(|e| e.online && rt.script_squads.values().any(|g| g.members.contains(&e.id)))
        .map(|e| (e.id, e.position, e.level_vertex_id))
        .collect::<Vec<_>>();
    let mut moved = None;
    let graph = rt.world.as_ref().unwrap().level_ai.as_ref().unwrap();
    for _ in 0..100 {
        sim.step(0.1);
        sim.step_online_squads(0.1, graph);
        moved = starts.iter().find(|(id, pos, node)| {
            let e = &sim.entities[id];
            e.online && e.position != *pos && e.level_vertex_id != *node
        });
        if moved.is_some() {
            break;
        }
    }
    let moving = moved.expect("a squad crossed a level.ai cell").0;
    check(&mut rt, moving, "moved");
    rt.execute_script(
        format!(
            "assert(rawequal(moving_refs[{moving}],level.object_by_id({moving}))); moving_refs=nil"
        )
        .as_bytes(),
        "@moving",
    )
    .unwrap();
    // Save in the middle of a second Lua trip and restore with a fresh VM.
    let ai = rt.world.as_ref().unwrap().level_ai.as_ref().unwrap();
    let sim = rt.alife.as_ref().unwrap();
    let from = ai
        .find_vertex_by_position(sim.entities[&stalker].position)
        .unwrap();
    let resume = ai.vertices[from as usize]
        .links
        .into_iter()
        .find(|&n| sim.script_accessible(stalker, ai, xray_script::LevelTarget::Vertex(n)))
        .unwrap();
    let expected = ai.vertex_position(resume).unwrap();
    rt.execute_script(
        format!("client_npc:set_dest_level_vertex_id({resume})").as_bytes(),
        "@before_save",
    )
    .unwrap();
    let sim = rt.alife.as_mut().unwrap();
    sim.step_online_squads(0.05, rt.world.as_ref().unwrap().level_ai.as_ref().unwrap());
    let saved = sim.entities[&stalker].clone();
    assert_ne!(saved.position, expected);
    let save = sim.export_to_scop(None);
    let nav = save
        .extra_chunks
        .iter()
        .find(|(tag, _)| tag.to_le_bytes() == *b"NAV1")
        .unwrap();
    assert_eq!(nav.1[..2], stalker.to_le_bytes());
    assert_eq!(nav.1[2..6], resume.to_le_bytes());
    let bytes = save.to_anomaly_scop_bytes().unwrap();
    sim.set_spatial_level("l02_garbage", false);
    assert!(
        !sim.export_to_scop(None)
            .extra_chunks
            .iter()
            .any(|(tag, _)| tag.to_le_bytes() == *b"NAV1")
    );
    sim.step(0.1);
    assert!(!sim.entities[&stalker].online);
    rt.execute_script(
        format!(
            r#"
        assert(not level.object_by_id({stalker}) and alife():object({stalker}))
        assert(not level.object_by_id({mutant}))
        assert(not pcall(function() client_npc:position() end))
        assert(not pcall(function() client_npc:level_vertex_id() end))
        assert(not pcall(function() client_npc:accessible(0) end))
        assert(not pcall(function() client_npc:set_dest_level_vertex_id(0) end))
    "#
        )
        .as_bytes(),
        "@offline",
    )
    .unwrap();
    let sim = rt.alife.as_mut().unwrap();
    sim.set_spatial_level("l01_escape", true);
    sim.step(0.1);
    check(&mut rt, stalker, "returned");
    rt.execute_script(
        format!("assert(not rawequal(client_npc,level.object_by_id({stalker})))").as_bytes(),
        "@reentered",
    )
    .unwrap();
    rt.destroy_session_entities();
    rt.scripts.execute(b"assert(not level.object_by_id(0) and not pcall(function() client_actor_ref:position() end))","@destroyed").unwrap();
    drop(rt);
    let mut rt = runtime(vfs, Some(&bytes), true);
    let restored = &rt.alife.as_ref().unwrap().entities[&stalker];
    assert_eq!(restored.position, saved.position);
    assert_eq!(restored.level_vertex_id, saved.level_vertex_id);
    check(&mut rt, stalker, "restored");
    let ai = rt.world.as_ref().unwrap().level_ai.as_ref().unwrap();
    let sim = rt.alife.as_mut().unwrap();
    for _ in 0..30 {
        sim.step_online_squads(0.1, ai);
        if sim.entities[&stalker].position == expected {
            break;
        }
    }
    assert_eq!(sim.entities[&stalker].position, expected);
    assert_eq!(sim.entities[&stalker].level_vertex_id, resume);
    assert!(
        !sim.export_to_scop(None)
            .extra_chunks
            .iter()
            .any(|(tag, _)| tag.to_le_bytes() == *b"NAV1")
    );
    check(&mut rt, stalker, "resumed destination");
    rt.execute_script(
        format!(
            "source_actor=level.object_by_id({actor}); source_npc=level.object_by_id({stalker})"
        )
        .as_bytes(),
        "@source",
    )
    .unwrap();
    let graph = rt.alife.as_ref().unwrap().game_graph().unwrap();
    let level = graph
        .header
        .levels
        .iter()
        .find(|l| l.name == "l02_garbage")
        .unwrap();
    let dest = graph
        .vertices
        .iter()
        .find(|v| v.level_id == level.id)
        .unwrap()
        .local_point;
    assert!(rt.initiate_level_transition("l02_garbage", dest, [0.; 3]));
    for _ in 0..40 {
        rt.step_frame().unwrap();
        if !rt.level_transition.is_loading() {
            break;
        }
    }
    assert_eq!(rt.level_transition.last_error, None);
    assert_eq!(rt.alife.as_ref().unwrap().level_name, "l02_garbage");
    check(&mut rt, actor, "new level");
    rt.execute_script(
        format!(
            r#"
        assert(not level.object_by_id({stalker}))
        assert(not pcall(function() source_actor:position() end))
        assert(not pcall(function() source_npc:level_vertex_id() end))
        assert(not rawequal(source_actor,db.actor))
    "#
        )
        .as_bytes(),
        "@destination",
    )
    .unwrap();
}

#[test]
#[ignore = "installed Anomaly 1.5.2 archives, shared C++ probe"]
fn stock_live_trace() {
    let (_overlay, vfs) =
        stock_overlay::StockOverlay::mount(std::env::var_os("XRAY_ANOMALY_ROOT").unwrap()).unwrap();
    let vfs = Arc::new(vfs);
    let mut config = EngineConfig::default();
    config.window.visible = false;
    let mut rt = EngineRuntime::new(config, false).unwrap();
    rt.attach_vfs(vfs.clone());
    rt.bootstrap_anomaly_scripts("-fsltx stock").unwrap();
    rt.start_game_from_vfs(&vfs, Some("levels/fake_start".into()), None)
        .unwrap();
    assert_eq!(
        rt.alife
            .as_ref()
            .unwrap()
            .host_actor()
            .unwrap()
            .level_vertex_id,
        315
    );
    rt.execute_script(b"XR_LIVE_CAPTURE=true", "@probe")
        .unwrap();
    for moved in [false, true] {
        if moved {
            rt.alife
                .as_mut()
                .unwrap()
                .set_host_camera_transform([0.1, 0.2, 0.1], 0., 0., [0.; 3]);
        }
        rt.scripts.take_logs();
        rt.execute_script(
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../scripts/live_object_probe.lua"
            )),
            "@live_probe",
        )
        .unwrap();
        let logs = rt.scripts.take_logs();
        eprintln!(
            "{}",
            logs.iter().find(|s| s.starts_with("XR_LIVE ")).unwrap()
        );
    }

    // _g.script extracts all three coordinates and both navigation IDs from
    // the client, then calls the original server squad factory.
    rt.execute_script(
        br#"
        local actor=assert(level.object_by_id(0))
        local squad=assert(alife_create("stalker_sim_squad_novice",actor))
        assert(squad.position:distance_to(actor:position())==0)
        assert(squad.m_level_vertex_id==actor:level_vertex_id())
        assert(squad.m_game_vertex_id==actor:game_vertex_id())
        assert(not level.object_by_id(squad.id))
    "#,
        "@spawn_from_client",
    )
    .unwrap();
    let sim = rt.alife.as_ref().unwrap();
    let id = *rt.script_squads.keys().next().unwrap();
    let squad = &sim.entities[&id];
    let actor = sim.host_actor().unwrap();
    assert_eq!(squad.position, actor.position);
    assert_eq!(squad.level_vertex_id, actor.level_vertex_id);
    assert_eq!(squad.game_vertex_id, actor.game_vertex_id);
    rt.remove_scripted_squad(id).unwrap();
}

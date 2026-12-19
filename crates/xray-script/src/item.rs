use super::{ScriptEngine, ScriptError, lua_string};

/// Snapshot shared by the engine's client inventory and the Lua factory instances.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemState {
    pub id: u16,
    pub parent: u16,
    pub class: [u8; 8],
    pub script_class: i32,
    pub name: String,
    pub section: String,
    pub position: [f32; 3],
    pub angle: [f32; 3],
    pub game_vertex: u16,
    pub level_vertex: u32,
    pub story: u32,
    pub condition: f32,
    pub can_take: bool,
    pub ammo_type: u8,
    pub addon_flags: u8,
    pub grenade_mode: bool,
    /// CSE_ALifeItemWeapon::a_elapsed_grenades, count in 0..6 and type in 6..8.
    pub grenade_feed: u8,
    pub fire_mode_index: u8,
    pub jammed: bool,
    pub upgrades: Vec<String>,
    pub allowed_upgrades: Vec<String>,
    pub capacity: u16,
    pub rounds: u16,
    pub uses: Option<u8>,
}

#[derive(Default)]
pub struct WeaponEdit {
    pub section: String,
    pub condition: Option<f32>,
    pub upgrade: Option<String>,
    allowed: Vec<String>,
}

// Lua calls are synchronous. Apply accepted edits at the next inventory sync,
// before the engine exports an object or writes the SCOP.
#[unsafe(no_mangle)]
unsafe extern "C" fn xray_rust_weapon_change(
    userdata: *mut std::ffi::c_void,
    id: u16,
    section: *const std::ffi::c_char,
    upgrade: *const std::ffi::c_char,
    condition: f32,
) -> std::ffi::c_int {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Some(host) = super::host_from_userdata(userdata) else {
            return 0;
        };
        let Some(edit) = host.weapon_edits.get_mut(&id) else {
            return 0;
        };
        if unsafe { super::c_string(section) } != Some(edit.section.as_str()) {
            return 0;
        }
        if upgrade.is_null() {
            if !(0.0..=1.0).contains(&condition) {
                return 0;
            }
            edit.condition = Some(condition);
        } else {
            let Some(name) = (unsafe { super::c_string(upgrade) }) else {
                return 0;
            };
            if edit.upgrade.is_some() || !edit.allowed.iter().any(|id| id == name) {
                return 0;
            }
            edit.upgrade = Some(name.to_owned());
        }
        1
    }))
    .unwrap_or(0)
}

impl ScriptEngine {
    pub fn take_weapon_edits(&mut self) -> Vec<(u16, WeaponEdit)> {
        self.host
            .weapon_edits
            .iter_mut()
            .filter_map(|(&id, edit)| {
                if edit.condition.is_none() && edit.upgrade.is_none() {
                    return None;
                }
                Some((
                    id,
                    WeaponEdit {
                        section: edit.section.clone(),
                        condition: edit.condition.take(),
                        upgrade: edit.upgrade.take(),
                        allowed: Vec::new(),
                    },
                ))
            })
            .collect()
    }
    pub fn clear_weapon_edits(&mut self) {
        self.host.weapon_edits.clear();
    }

    // The Rust actor and script pair already exist when its children go online.
    #[allow(clippy::too_many_arguments)]
    pub fn publish_item_owner(
        &mut self,
        id: u16,
        parent: u16,
        cls: i32,
        section: &str,
        name: &str,
        position: [f32; 3],
        angle: [f32; 3],
        game: u16,
        level: u32,
        story: u32,
    ) -> Result<(), ScriptError> {
        let [x, y, z] = position;
        let [ax, ay, az] = angle;
        let source = format!(
            r#"
            local r=debug.getregistry()
            local s=assert(r['xray.engine.server_objects'][{id}])
            local c=assert(r['xray.engine.client_objects'][{id}])
            s:_set_state({id},{parent},{cls},{name},{x},{y},{z},{ax},{ay},{az})
            s:_set_location(true,{level},{game},{story})
            c:_set_identity({id},{parent},{cls},{section},{name},{x},{y},{z})
        "#,
            name = lua_string(name),
            section = lua_string(section)
        );
        self.execute(source.as_bytes(), "@xray/item_owner.lua")
    }

    /// Retain the constructor results for the whole online period, including
    /// ownership changes. Publish state before calling the stock item binder.
    pub fn publish_item(
        &mut self,
        state: &ItemState,
        create: bool,
        custom_data: &str,
    ) -> Result<(), ScriptError> {
        let id = state.id;
        let class = std::str::from_utf8(&state.class)
            .expect("ASCII CLSID")
            .trim_end();
        if create {
            self.create_server_object(class, &state.section, id)?;
            if let Err(err) = self.create_client_object(class, id) {
                self.destroy_server_object(id)?;
                return Err(err);
            }
        }
        let [x, y, z] = state.position;
        let [ax, ay, az] = state.angle;
        let source = format!(
            r#"
            local r=debug.getregistry()
            local s=assert(r['xray.engine.server_objects'][{id}])
            local c=assert(r['xray.engine.client_objects'][{id}])
            s:_set_state({id},{parent},{cls},{name},{x},{y},{z},{ax},{ay},{az})
            s:_set_location(true,{level},{game},{story})
            s.condition={condition}
            if {is_box} then
                s:_set_box({capacity},{rounds})
            elseif {capacity}>0 then
                s:_set_magazine({capacity},{rounds},{ammo_type},{flags})
                c:_set_weapon_details({ammo_type},{flags})
            end
            if {bolt} then c._can_take={can_take} end
            c:_set_identity({id},{parent},{cls},{section},{name},{x},{y},{z})
            c:_set_item_state({condition},{rounds},{capacity},{uses},{ax},{ay},{az})
            c:_set_operation({mode},{jammed},{grenade_mode},{grenade_feed})
            s:_clear_upgrades()
            for _,up in ipairs({{{upgrades}}}) do s:add_upgrade(up) c:_mirror_upgrade(up) end
            if {create} then
                s:_set_spawn_ini(ini_file({{custom_data={custom_data}}}))
                s:on_before_register()
                s:on_register()
            end
        "#,
            bolt = class == "II_BOLT",
            can_take = state.can_take,
            custom_data = lua_string(custom_data),
            parent = state.parent,
            cls = state.script_class,
            name = lua_string(&state.name),
            section = lua_string(&state.section),
            level = state.level_vertex,
            game = state.game_vertex,
            story = state.story,
            is_box = matches!(
                class,
                "AMMO"
                    | "AMMO_S"
                    | "S_VOG25"
                    | "S_M209"
                    | "S_OG7B"
                    | "A_VOG25"
                    | "A_M209"
                    | "A_OG7B"
            ),
            mode = state.fire_mode_index,
            jammed = state.jammed,
            grenade_mode = state.grenade_mode,
            grenade_feed = state.grenade_feed,
            upgrades = state
                .upgrades
                .iter()
                .map(|s| lua_string(s))
                .collect::<Vec<_>>()
                .join(","),
            flags = state.addon_flags,
            ammo_type = state.ammo_type,
            condition = state.condition,
            capacity = state.capacity,
            rounds = state.rounds,
            uses = state.uses.unwrap_or_default()
        );
        if state.parent != u16::MAX && state.capacity > 0 && class.starts_with("WP_") {
            self.host.weapon_edits.insert(
                id,
                WeaponEdit {
                    section: state.section.clone(),
                    allowed: state.allowed_upgrades.clone(),
                    ..Default::default()
                },
            );
        } else {
            self.host.weapon_edits.remove(&id);
        }
        let result = self.execute(source.as_bytes(), "@xray/item_state.lua");
        if result.is_err() {
            self.host.weapon_edits.remove(&id);
        }
        if create && result.is_err() {
            self.destroy_client_object(id)?;
            self.destroy_server_object(id)?;
        }
        result
    }

    pub fn retire_item(&mut self, id: u16) -> Result<(), ScriptError> {
        self.host.weapon_edits.remove(&id);
        let result=self.execute(format!("local s=debug.getregistry()['xray.engine.server_objects'][{id}]; if s then s:on_unregister() end").as_bytes(),"@xray/item_unregister.lua");
        self.destroy_client_object(id)?;
        self.destroy_server_object(id)?;
        result
    }
}

impl ScriptEngine {
    /// Resolve the original game callback, including changes to difficulty made
    /// after the actor was created. Without a callback CBolt keeps its item.
    pub fn bolt_is_limited(&mut self, actor: u16, eco: u32) -> Result<bool, ScriptError> {
        let source = format!(
            r#"
            local r=debug.getregistry()
            local callback=_G.CBolt__State
            if callback and game_difficulties and not game_difficulties.get_eco_factor("type") then
                game_difficulties.setup_eco_factors({eco})
            end
            r['xray.bolt.limited']=callback and callback({actor}) or false
        "#
        );
        self.execute(source.as_bytes(), "@xray/bolt_state.lua")?;
        self.read_flag_registry("xray.bolt.limited")
    }
}

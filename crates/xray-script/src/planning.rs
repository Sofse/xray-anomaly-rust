use super::*;
use std::fmt::Write;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeaponPosture {
    InHand,
    Strapped,
    Hidden,
}

pub struct AnimpointAction {
    pub cover: u16,
    pub state: String,
    pub idle: String,
    pub entry: Option<String>,
    pub exit: Option<String>,
    pub weapon: WeaponPosture,
}

pub struct PostLook {
    pub path: String,
    pub index: usize,
    pub posture: Option<WeaponPosture>,
    pub wait: Option<std::time::Duration>,
}

impl PostLook {
    /// A stop without a path_look has a clock but no sight target.
    pub fn into_target(self) -> Option<(String, usize)> {
        (self.path != "-").then_some((self.path, self.index))
    }
}

impl ScriptEngine {
    pub fn bind_stalker_profile(
        &mut self,
        id: u16,
        community: &str,
        trader: &xray_formats::spawns::AlifeTraderAbstractState,
    ) -> Result<(), ScriptError> {
        let code = format!(
            "debug.getregistry()['xray.alife.planning'].stalker({id},{},{},{},{},{})",
            lua_string(community),
            lua_string(&trader.character_profile),
            lua_string(&trader.character_name),
            trader.rank,
            trader.reputation
        );
        self.execute(code.as_bytes(), "@xray/stalker.lua")
    }

    pub fn bind_planning_graph(
        &mut self,
        graph: &xray_formats::ai_graph::GameGraph,
        level: u8,
        info: &[(u16, Vec<String>)],
    ) -> Result<(), ScriptError> {
        self.execute(include_bytes!("planning.lua"), "@xray/planning.lua")?;
        let mut src = String::from(
            "local r=debug.getregistry(); local p=r['xray.alife.planning']; local info={}; r['xray.alife.info']=info\n",
        );
        // axr_companions registers effects in xr_effects, which constructs
        // particle and sound resources at module load, before any playback.
        let vfs = self.host.vfs.as_ref().ok_or_else(|| ScriptError {
            source: "planning".into(),
            message: "VFS unavailable".into(),
        })?;
        let library = xray_formats::load_particles_from_vfs(vfs).map_err(|e| ScriptError {
            source: "particles.xr".into(),
            message: format!("{e:?}"),
        })?;
        for (name, kind) in library
            .effects
            .iter()
            .map(|e| (&e.name, "effect"))
            .chain(library.groups.iter().map(|g| (&g.name, "group")))
        {
            writeln!(src, "p.particles[{}]='{kind}'", lua_string(name)).unwrap();
        }
        src.push_str("r['xray.alife.level_names']={}\n");
        for entry in &graph.header.levels {
            writeln!(
                src,
                "r['xray.alife.level_names'][{}]={}",
                entry.id,
                lua_string(&entry.name)
            )
            .unwrap();
        }
        for (i, v) in graph
            .vertices
            .iter()
            .enumerate()
            .filter(|(_, v)| v.level_id == level)
        {
            let [x, y, z] = v.global_point;
            writeln!(src, "p.vertex({i},{level},{x},{y},{z})").unwrap();
        }
        for (id, values) in info {
            writeln!(src, "info[{id}]={{}}").unwrap();
            for name in values {
                writeln!(src, "info[{id}][{}]=true", lua_string(name)).unwrap();
            }
        }
        self.execute(src.as_bytes(), "@xray/planning_graph.lua")
    }
    pub fn bind_patrols(
        &mut self,
        paths: &std::collections::BTreeMap<String, xray_formats::spawns::PatrolPath>,
    ) -> Result<(), ScriptError> {
        let mut code = String::from("local p=debug.getregistry()['xray.alife.planning'].paths\n");
        for (name, path) in paths {
            write!(code, "p[{}]={{", lua_string(name)).unwrap();
            for point in &path.points {
                let [x, y, z] = point.pos;
                write!(
                    code,
                    "{{{},{},{},{},{x},{y},{z}}},",
                    point.game_vertex_id,
                    point.level_vertex_id,
                    point.flags,
                    lua_string(&point.name)
                )
                .unwrap();
            }
            code.push_str("}\n");
        }
        self.execute(code.as_bytes(), "@xray/patrols.lua")
    }
    pub fn register_cover(&mut self, id: u16, description: &str) -> Result<(), ScriptError> {
        self.execute(
            format!(
                "debug.getregistry()['xray.alife.planning'].cover({id},{})",
                lua_string(description)
            )
            .as_bytes(),
            "@xray/cover.lua",
        )
    }

    pub fn animpoint(
        &mut self,
        smart: u16,
        id: u16,
        saved: &str,
    ) -> Result<Option<AnimpointAction>, ScriptError> {
        let row = self.planning_result(&format!(
            "debug.getregistry()['xray.alife.planning'].animpoint({smart},{id},{})",
            lua_string(saved)
        ))?;
        let fields: Vec<_> = row.split_whitespace().collect();
        let [cover, state, clip, weapon, entry, exit] = fields.as_slice() else {
            return Ok(None);
        };
        let posture = match *weapon {
            "strapped" => WeaponPosture::Strapped,
            "unstrapped" => WeaponPosture::InHand,
            "none" => WeaponPosture::Hidden,
            _ => return Ok(None),
        };
        Ok(cover.parse().ok().map(|id| AnimpointAction {
            cover: id,
            state: (*state).into(),
            idle: (*clip).into(),
            weapon: posture,
            entry: (*entry != "-").then(|| (*entry).into()),
            exit: (*exit != "-").then(|| (*exit).into()),
        }))
    }

    pub fn post_look(
        &mut self,
        smart: u16,
        id: u16,
        saved: Option<usize>,
    ) -> Result<Option<PostLook>, ScriptError> {
        self.post_look_at(smart, id, 0, saved)
    }

    pub fn post_look_at(
        &mut self,
        smart: u16,
        id: u16,
        point: usize,
        saved: Option<usize>,
    ) -> Result<Option<PostLook>, ScriptError> {
        let index = saved.map_or_else(|| "nil".into(), |n| n.to_string());
        let row = self.planning_result(&format!(
            "debug.getregistry()['xray.alife.planning'].post_look({smart},{id},{point},{index})"
        ))?;
        if row.is_empty() {
            return Ok(None);
        }
        let error = || ScriptError {
            source: "move_mgr.choose_look_point".into(),
            message: "invalid look point".into(),
        };
        let mut fields = row.splitn(4, ' ');
        let index = fields
            .next()
            .and_then(|n| n.parse().ok())
            .ok_or_else(error)?;
        let posture = match fields.next() {
            Some("unstrapped") => Some(WeaponPosture::InHand),
            Some("strapped") => Some(WeaponPosture::Strapped),
            Some("none") => Some(WeaponPosture::Hidden),
            _ => None,
        };
        let wait = match fields.next().ok_or_else(error)? {
            "-1" => None,
            ms => Some(
                std::time::Duration::try_from_secs_f64(
                    ms.parse::<f64>().map_err(|_| error())? / 1000.,
                )
                .map_err(|_| error())?,
            ),
        };
        let path = fields.next().ok_or_else(error)?;
        Ok(Some(PostLook {
            path: path.into(),
            index,
            posture,
            wait,
        }))
    }

    pub fn monster_home(&mut self, smart: u16, id: u16) -> Result<Option<[f32; 3]>, ScriptError> {
        let row = self.planning_result(&format!(
            "debug.getregistry()['xray.alife.planning'].home({smart},{id})"
        ))?;
        if row.is_empty() {
            return Ok(None);
        }
        let mut fields = row.split_whitespace();
        let mut radii = [0f32; 3];
        for value in &mut radii {
            *value = fields
                .next()
                .and_then(|v| v.parse().ok())
                .unwrap_or(f32::NAN);
        }
        let [min, mid, max] = radii;
        if !(0. < min && min <= mid && mid <= max && max.is_finite()) {
            return Err(ScriptError {
                source: "mob_home".into(),
                message: "invalid home radii".into(),
            });
        }
        Ok(Some(radii))
    }

    pub fn local_job(
        &mut self,
        smart: u16,
        id: u16,
        prior: &str,
    ) -> Result<Option<(String, String)>, ScriptError> {
        let row = self.planning_result(&format!(
            "debug.getregistry()['xray.alife.planning'].job({smart},{id},{})",
            lua_string(prior)
        ))?;
        Ok(row
            .split_once(' ')
            .map(|(section, path)| (section.into(), path.into())))
    }

    pub fn register_planning_smart(&mut self, id: u16, cfg: &str) -> Result<(), ScriptError> {
        self.execute(
            format!(
                "debug.getregistry()['xray.alife.planning'].register({id},{})",
                lua_string(cfg)
            )
            .as_bytes(),
            "@xray/planning_smart.lua",
        )
    }
    pub fn plan_squad(
        &mut self,
        id: u16,
        restore: Option<u16>,
    ) -> Result<(u16, u16, u32, bool), ScriptError> {
        let target = restore.map_or_else(|| "nil".into(), |x| x.to_string());
        let value = self.planning_result(&format!(
            "debug.getregistry()['xray.alife.planning'].plan({id},{target})"
        ))?;
        if value == "waiting" {
            return Err(ScriptError {
                source: "sim_board.get_squad_target".into(),
                message: "no eligible simulation target".into(),
            });
        }
        let mut parts = value.split_whitespace();
        let err = || ScriptError {
            source: "get_current_task".into(),
            message: "invalid smart terrain task".into(),
        };
        Ok((
            parts.next().and_then(|x| x.parse().ok()).ok_or_else(err)?,
            parts.next().and_then(|x| x.parse().ok()).ok_or_else(err)?,
            parts.next().and_then(|x| x.parse().ok()).ok_or_else(err)?,
            match parts.next() {
                Some("0") => false,
                Some("1") => true,
                _ => return Err(err()),
            },
        ))
    }

    pub fn stalker_loadout(
        &mut self,
        id: u16,
        visual: &str,
    ) -> Result<Vec<(String, u8, u8)>, ScriptError> {
        self.load_anomaly_namespace("xrs_rnd_npc_loadout")?;
        let rows = self.planning_result(&format!(
            "debug.getregistry()['xray.alife.planning'].loadout({id},{})",
            lua_string(visual)
        ))?;
        rows.lines()
            .map(|line| {
                let err = || ScriptError {
                    source: "xrs_rnd_npc_loadout".into(),
                    message: format!("invalid item {line}"),
                };
                let mut fields = line.split_whitespace();
                let section = fields.next().ok_or_else(err)?;
                let ammo = fields.next().and_then(|v| v.parse().ok()).ok_or_else(err)?;
                let flags = fields.next().and_then(|v| v.parse().ok()).ok_or_else(err)?;
                if fields.next().is_some() {
                    return Err(err());
                }
                Ok((section.into(), ammo, flags))
            })
            .collect()
    }

    pub fn squad_profiles(&mut self, section: &str) -> Result<Vec<String>, ScriptError> {
        let value = self.planning_result(&format!(
            "debug.getregistry()['xray.alife.planning'].profiles({})",
            lua_string(section)
        ))?;
        Ok(value.split_whitespace().map(str::to_owned).collect())
    }

    fn planning_result(&mut self, code: &str) -> Result<String, ScriptError> {
        unsafe extern "C" {
            fn lua_getfield(l: *mut LuaState, idx: c_int, key: *const c_char);
        }
        let _guard = lock_luajit();
        self.execute_locked(code.as_bytes(), "@xray/plan_squad.lua")?;
        let l = self.state.as_ptr();
        let value = unsafe {
            lua_getfield(l, -10000, c"xray.alife.result".as_ptr());
            let mut n = 0;
            let p = lua_tolstring(l, -1, &mut n);
            let result = if p.is_null() {
                String::new()
            } else {
                String::from_utf8_lossy(slice::from_raw_parts(p.cast::<u8>(), n)).into_owned()
            };
            lua_settop(l, 0);
            result
        };
        Ok(value)
    }
}

impl ScriptEngine {
    pub fn initial_squads(
        &mut self,
        archive: &xray_formats::spawns::AlifeSpawnArchive,
    ) -> Result<Vec<(u16, String)>, ScriptError> {
        let mut code = String::from("local outside={}\n");
        for entry in &archive.spawns {
            if entry.spawn.section == "smart_terrain" {
                writeln!(
                    code,
                    "outside[{}]={{spawn_id={}}}",
                    lua_string(&entry.spawn.name_replace),
                    entry.spawn_id
                )
                .unwrap();
            }
        }
        code.push_str("debug.getregistry()['xray.alife.planning'].initial(outside)");
        let raw = self.planning_result(&code)?;
        raw.lines()
            .map(|line| {
                line.split_once(' ')
                    .and_then(|(id, section)| Some((id.parse().ok()?, section.to_owned())))
                    .ok_or_else(|| ScriptError {
                        source: "fill_start_position".into(),
                        message: format!("Invalid spawn request {line}"),
                    })
            })
            .collect()
    }
}

impl ScriptEngine {
    pub fn population_state(
        &mut self,
        groups: &[u16],
        saved: Option<&str>,
    ) -> Result<String, ScriptError> {
        let ids = groups
            .iter()
            .map(u16::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let bridge = "debug.getregistry()['xray.alife.planning']";
        if let Some(data) = saved {
            self.execute(
                format!(
                    "{bridge}.restore_population({},{{{ids}}})",
                    lua_string(data)
                )
                .as_bytes(),
                "@xray/resume_population.lua",
            )?;
        }
        self.planning_result(&format!("{bridge}.snapshot({{{ids}}})"))
    }

    pub fn next_respawn(
        &mut self,
        actor: [f32; 3],
        created: Option<u16>,
    ) -> Result<Option<(u16, String)>, ScriptError> {
        let [x, y, z] = actor;
        let result = created.map_or_else(|| "nil".into(), |id| id.to_string());
        let value = self.planning_result(&format!(
            "debug.getregistry()['xray.alife.planning'].respawn({x},{y},{z},{result})"
        ))?;
        if value.is_empty() {
            return Ok(None);
        }
        let pair = value
            .split_once(' ')
            .and_then(|(id, section)| Some((id.parse().ok()?, section.to_owned())));
        pair.map(Some).ok_or_else(|| ScriptError {
            source: "try_respawn".into(),
            message: "invalid spawn response".into(),
        })
    }
}

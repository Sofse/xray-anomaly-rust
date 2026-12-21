use super::HostState;

/// Commands with an existing EngineRuntime consumer. Keep order across cfg_load.
#[derive(Debug, PartialEq)]
pub enum EngineCommand {
    Sun(bool),
    VolumetricShafts(bool),
    TextureLod(u32),
    GeometryLod(f32),
    GrassDensity(f32),
    GrassRadius(u32),
    VisibilityScale(f32),
    WeaponDegradation(f32),
    MusicVolume(f32),
    FieldOfView(f32),
    HudFieldOfView(f32),
    Vsync(bool),
    FrameLimit(u32),
    ScreenMode(bool),
    Resolution([u32; 2]),
    SaveSettings,
    /// Activate, deactivate, or toggle the original main menu.
    MainMenu(Option<bool>),
    /// Start a new/loaded single-player or ALife session from the original menu console command.
    StartSession {
        server_args: String,
        client_args: String,
    },
    /// Disconnect active session and return to title menu.
    Disconnect,
    Quit,
}

#[derive(Clone, Copy)]
enum CommandOutcome {
    Handled,
    Unsupported,
    Invalid,
    LoadFailed,
}

impl HostState {
    fn reject_command(&mut self, command: &str, outcome: CommandOutcome) -> CommandOutcome {
        let diagnostic = match outcome {
            CommandOutcome::Unsupported => "unsupported console command",
            CommandOutcome::Invalid => "invalid console command syntax",
            CommandOutcome::LoadFailed => "configuration load failed",
            CommandOutcome::Handled => unreachable!("a handled command was rejected"),
        };
        self.logs.push(format!("{diagnostic}: {command}"));
        self.rejected_commands.push(command.to_owned());
        outcome
    }

    pub(super) fn console(&mut self, command: &str, depth: u8) -> bool {
        matches!(
            self.dispatch_command(command, depth),
            CommandOutcome::Handled
        )
    }

    fn dispatch_command(&mut self, command: &str, depth: u8) -> CommandOutcome {
        if command.is_empty() || command.starts_with("//") {
            return CommandOutcome::Handled;
        }
        let (name, value) = command
            .split_once(char::is_whitespace)
            .unwrap_or((command, ""));
        let value = value.trim();
        let name = name.to_ascii_lowercase();
        if matches!(
            name.as_str(),
            "bind" | "bind_sec" | "unbind" | "unbind_sec" | "unbindall"
        ) {
            if self.keys.apply_line(command) {
                self.console_commands.push(command.into());
                return CommandOutcome::Handled;
            }
            return self.reject_command(command, CommandOutcome::Invalid);
        }
        if name == "cfg_load" {
            return if value.is_empty() {
                self.reject_command(command, CommandOutcome::Invalid)
            } else {
                self.load_config(value, depth)
            };
        }
        let flag = match value {
            "on" | "true" | "1" => Some(true),
            "off" | "false" | "0" => Some(false),
            _ => None,
        };
        let number = value.parse::<f32>().ok().filter(|x| x.is_finite());
        let action = match name.as_str() {
            "fov" => number
                .filter(|value| (5.0..=180.0).contains(value))
                .map(EngineCommand::FieldOfView),
            "hud_fov" => number
                .filter(|value| (0.1..=1.0).contains(value))
                .map(EngineCommand::HudFieldOfView),
            "rs_v_sync" => flag.map(EngineCommand::Vsync),
            "r__framelimit" => value
                .parse::<u32>()
                .ok()
                .filter(|value| *value <= 500)
                .map(EngineCommand::FrameLimit),
            "rs_screenmode" => match value {
                "windowed" => Some(EngineCommand::ScreenMode(false)),
                "fullscreen" | "borderless" => Some(EngineCommand::ScreenMode(true)),
                _ => None,
            },
            "vid_mode" => value.split_once('x').and_then(|(width, height)| {
                let (width, height) = (width.parse().ok()?, height.parse().ok()?);
                ((640..=16384).contains(&width) && (480..=16384).contains(&height))
                    .then_some(EngineCommand::Resolution([width, height]))
            }),
            "cfg_save" if value.is_empty() => Some(EngineCommand::SaveSettings),
            "quit" if value.is_empty() => Some(EngineCommand::Quit),
            "disconnect" if value.is_empty() => Some(EngineCommand::Disconnect),
            "start" if !value.is_empty() => {
                // C++ CCC_Start: `start server(<args>) client(<args>)`
                let extract = |key: &str| -> Option<String> {
                    let pos = value.find(key)?;
                    let rest = &value[pos + key.len()..];
                    let end = rest.find(')')?;
                    Some(rest[..end].trim().to_owned())
                };
                match (extract("server("), extract("client(")) {
                    (Some(server_args), Some(client_args)) if !server_args.is_empty() => {
                        Some(EngineCommand::StartSession {
                            server_args,
                            client_args,
                        })
                    }
                    _ => None,
                }
            }
            "main_menu" => match value {
                "" => Some(EngineCommand::MainMenu(None)),
                "on" | "1" => Some(EngineCommand::MainMenu(Some(true))),
                "off" | "0" => Some(EngineCommand::MainMenu(Some(false))),
                _ => None,
            },
            "r__clear_models_on_unload" => {
                let Some(enabled) = flag else {
                    return self.reject_command(command, CommandOutcome::Invalid);
                };
                self.clear_models_on_unload = enabled;
                self.console_commands.push(command.into());
                return CommandOutcome::Handled;
            }
            "r2_sun" => flag.map(EngineCommand::Sun),
            "r2_sunshafts_mode" => match value {
                "volumetric" | "combined" => Some(EngineCommand::VolumetricShafts(true)),
                "off" | "screenspace" => Some(EngineCommand::VolumetricShafts(false)),
                _ => None,
            },
            "r__detail_density" => number.map(|x| EngineCommand::GrassDensity(x.clamp(0.04, 1.0))),
            "r__detail_radius" => value
                .parse::<u32>()
                .ok()
                .map(|x| EngineCommand::GrassRadius(x.min(250))),
            "r__geometry_lod" => number
                .filter(|x| (0.1..=1.5).contains(x))
                .map(EngineCommand::GeometryLod),
            "wpn_degradation" => number
                .filter(|value| (0.1..=2.0).contains(value))
                .map(EngineCommand::WeaponDegradation),
            "rs_vis_distance" => number
                .filter(|value| (0.4..=1.5).contains(value))
                .map(EngineCommand::VisibilityScale),
            "texture_lod" => value
                .parse::<u32>()
                .ok()
                .filter(|x| *x <= 4)
                .map(EngineCommand::TextureLod),
            "snd_volume_music" => number.filter(|x| (0.0..=1.0).contains(x)).map(|x| {
                self.music_volume = x;
                EngineCommand::MusicVolume(x)
            }),
            _ => return self.reject_command(command, CommandOutcome::Unsupported),
        };
        let Some(action) = action else {
            return self.reject_command(command, CommandOutcome::Invalid);
        };
        if !value.is_empty()
            && matches!(
                action,
                EngineCommand::Sun(_)
                    | EngineCommand::VolumetricShafts(_)
                    | EngineCommand::TextureLod(_)
                    | EngineCommand::GeometryLod(_)
                    | EngineCommand::GrassDensity(_)
                    | EngineCommand::GrassRadius(_)
                    | EngineCommand::VisibilityScale(_)
                    | EngineCommand::WeaponDegradation(_)
                    | EngineCommand::MusicVolume(_)
                    | EngineCommand::FieldOfView(_)
                    | EngineCommand::HudFieldOfView(_)
                    | EngineCommand::Vsync(_)
                    | EngineCommand::FrameLimit(_)
                    | EngineCommand::ScreenMode(_)
                    | EngineCommand::Resolution(_)
            )
            && let Ok(value) = std::ffi::CString::new(value)
        {
            self.console_values.insert(name, value);
        }
        self.engine_commands.push(action);
        self.console_commands.push(command.into());
        CommandOutcome::Handled
    }

    // CCC_LoadCFG::Execute dispatches lines in file order. Restrict reads to mounted
    // gamedata. Console::Execute has no return value. Unknown commands and invalid
    // arguments are logged per line without failing the enclosing profile.
    fn load_config(&mut self, value: &str, depth: u8) -> CommandOutcome {
        if depth >= 8 {
            return self.reject_command("cfg_load nesting limit", CommandOutcome::LoadFailed);
        }
        let Some(vfs) = &self.vfs else {
            return self.reject_command("cfg_load without VFS", CommandOutcome::LoadFailed);
        };
        let base = vfs.update_path("$game_data$", "").unwrap_or_default();
        let value = value.replace('/', "\\");
        let relative = value.strip_prefix(&base).unwrap_or(&value);
        let path = std::path::Path::new(relative).with_extension("ltx");
        let name = path.to_string_lossy();
        if path.is_absolute() || name.contains(':') || name.split('\\').any(|p| p == "..") {
            return self.reject_command(
                "cfg_load outside mounted gamedata",
                CommandOutcome::LoadFailed,
            );
        }
        let Ok(profile) = vfs.read_to_string_lossy(&name) else {
            return self.reject_command(&format!("cfg_load {name}"), CommandOutcome::LoadFailed);
        };
        self.trace.push(format!("cfg_load {name}"));
        let mut load_failed = false;
        for (index, line) in profile.lines().enumerate() {
            let diagnostic = match self.dispatch_command(line.trim(), depth + 1) {
                CommandOutcome::Handled => continue,
                CommandOutcome::Unsupported => "unsupported",
                CommandOutcome::Invalid => "invalid syntax",
                CommandOutcome::LoadFailed => {
                    load_failed = true;
                    "configuration load failed"
                }
            };
            self.trace
                .push(format!("{diagnostic} {name}:{} {line}", index + 1));
        }
        if load_failed {
            CommandOutcome::LoadFailed
        } else {
            CommandOutcome::Handled
        }
    }
}

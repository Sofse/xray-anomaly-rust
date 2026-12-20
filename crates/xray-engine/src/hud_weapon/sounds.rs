//! HUD_SOUND_COLLECTION_LAYERED. Each sequential layer plays one numbered variant.
use super::*;

#[derive(Clone, Debug, PartialEq)]
struct Sample {
    path: String,
    volume: f32,
    delay: f32,
}

impl Sample {
    fn parse(value: &str) -> Option<Self> {
        let mut fields = value.split(',').map(str::trim);
        let path = fields.next()?.trim_matches('"');
        if path.is_empty() {
            return None;
        }
        let mut number = |fallback| {
            fields
                .next()
                .and_then(|v| v.parse::<f32>().ok())
                .filter(|v| v.is_finite())
                .unwrap_or(fallback)
        };
        Some(Self {
            path: path.to_owned(),
            volume: number(1.),
            delay: number(0.),
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct WeaponSounds {
    layers: BTreeMap<&'static str, Vec<Vec<Sample>>>,
    hud_volume: f32,
}

impl WeaponSounds {
    pub(super) fn load(cfg: &OwnedLtxDocument, section: &str, missile: Option<&str>) -> Self {
        let mut sounds = Self {
            layers: BTreeMap::new(),
            hud_volume: cfg.read_f32("hud_sound", "hud_sound_vol_k", 1.),
        };
        for key in [
            "snd_shoot",
            "snd_shoot_grenade",
            "snd_silncer_shot",
            "snd_reload",
            "snd_reload_empty",
            "snd_reload_misfire",
            "snd_reload_grenade",
            "snd_open_weapon",
            "snd_add_cartridge",
            "snd_close_weapon",
            "snd_holster",
            "snd_draw",
            "snd_empty",
            "snd_throw",
            "snd_checkout",
            "snd_explode",
        ] {
            let owner = if key == "snd_explode" {
                missile.unwrap_or(section)
            } else {
                section
            };
            let Some(alias) = cfg.read_str(owner, key).and_then(Sample::parse) else {
                continue;
            };
            let variants = |owner: &str, line: &str| {
                (0..)
                    .map_while(|i| {
                        let name = if i == 0 {
                            line.to_owned()
                        } else {
                            format!("{line}{i}")
                        };
                        let sample = Sample::parse(cfg.read_str(owner, &name)?)?;
                        (!cfg.sections.contains_key(&sample.path)).then_some(sample)
                    })
                    .collect::<Vec<_>>()
            };
            let layers = if cfg.sections.contains_key(&alias.path) {
                (1..)
                    .map(|i| variants(&alias.path, &format!("snd_{i}_layer")))
                    .take_while(|layer| !layer.is_empty())
                    .collect()
            } else {
                let samples = variants(owner, key);
                if samples.is_empty() {
                    continue;
                }
                vec![samples]
            };
            if !layers.is_empty() {
                sounds.layers.insert(key, layers);
            }
        }
        sounds
    }
    pub(super) fn play(
        &self,
        aud: &mut AudioManager,
        key: &str,
        pos: [f32; 3],
        velocity: [f32; 3],
        hud: bool,
        random: &mut u64,
    ) -> f32 {
        let Some(layers) = self.layers.get(key) else {
            return 0.;
        };
        let report = matches!(key, "snd_shoot" | "snd_silncer_shot" | "snd_shoot_grenade");
        let mut hearing_distance: f32 = 0.;
        for layer in layers {
            if layer.is_empty() {
                continue;
            }
            *random = random.wrapping_mul(6364136223846793005).wrapping_add(1);
            let sample = &layer[((*random >> 32) as usize) % layer.len()];
            let gain = sample.volume * if hud { self.hud_volume } else { 1. };
            let voice = aud.play_weapon_layer(&sample.path, pos, velocity, hud, gain, sample.delay);
            if report
                && let Some((distance, _)) = voice.and_then(|id| aud.ai_sound_parameters(id))
            {
                hearing_distance = hearing_distance.max(distance);
            }
        }
        hearing_distance
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xray_core::ltx_loader::LoadedLtxSource;

    #[test]
    #[ignore = "requires installed Anomaly Ogg resources"]
    fn stock_weapon_sounds_decode_mix_and_retire() {
        let vfs = Arc::new(
            VirtualFileSystem::mount_game_root(std::env::var_os("XRAY_ANOMALY_ROOT").unwrap())
                .unwrap(),
        );
        let settings = xray_formats::vfs_bridge::load_system_ltx_from_vfs(&vfs).unwrap();
        for (section, action, silenced) in [
            ("wpn_ak74", "snd_shoot", false),
            ("wpn_ak74", "snd_shoot", true),
            ("wpn_ak74", "snd_reload", false),
            ("wpn_mp133", "snd_add_cartridge", false),
            ("wpn_mp133", "snd_close_weapon", false),
            ("stationary_mgun", "snd_shoot", false),
        ] {
            let mut audio = AudioManager::new_headless();
            audio.attach_vfs(Arc::clone(&vfs));
            let mut hud = HudWeaponController::default();
            let mut spec = hud.active_weapon().clone();
            spec.section = section.into();
            let ammo = settings
                .read_str(section, "ammo_class")
                .unwrap()
                .split(',')
                .next()
                .unwrap();
            spec.configure_operation(
                &settings,
                &crate::ui_inventory::InventoryItem::from_section(1, section),
                ammo.trim(),
            );
            if let Some(op) = &mut spec.operation {
                op.silenced = silenced;
            }
            let label = format!("{section}/{action}/silenced={silenced}");
            let source_key = if silenced { "snd_silncer_shot" } else { action };
            let sound = WeaponSounds::load(&settings, section, None);
            assert!(
                sound.layers.contains_key(source_key),
                "configuration: {label}"
            );
            if section == "stationary_mgun" {
                // The affût uses the ordinary configured report path.
                apply_weapon_sound_config(&mut spec, &settings);
                assert_eq!(spec.shoot_sound, r"weapons\pkm_shot");
                hud.play_report(&mut audio, &spec, [0., 0., 1.], [0.; 3], false);
            } else if action == "snd_shoot" {
                hud.play_report(&mut audio, &spec, [0.; 3], [0.; 3], true);
            } else {
                *hud.active_weapon_mut() = spec;
                hud.play_action(&mut audio, action, [0.; 3], [0.; 3]);
            }
            let stats = audio.stats();
            assert!(stats.cached_clips > 0, "decoded clip: {label}");
            assert!(stats.active_voices > 0, "scheduled voice: {label}");
            let mut peak = 0.0_f32;
            for _ in 0..12 {
                peak = audio
                    .mix_headless_frames(stats.sample_rate as usize)
                    .into_iter()
                    .fold(peak, |peak, sample| peak.max(sample.abs()));
                if audio.stats().active_voices == 0 {
                    break;
                }
            }
            assert!(peak > 0., "nonzero mixed PCM: {label}");
            assert_eq!(audio.stats().active_voices, 0, "retired voice: {label}");
            eprintln!(
                "{label}: {} decoded clip(s), peak {peak:.4}",
                stats.cached_clips
            );
        }
    }

    #[test]
    fn quoted_layer_alias_is_resolved_and_empty_layer_is_absent() {
        let config = OwnedLtxDocument::from_sources(&[LoadedLtxSource {
            virtual_path: "sounds.ltx".into(),
            depth: 0,
            text: r#"
[weapon]
snd_reload = "reload_layers", 1.0
snd_reload_empty = "empty_layers", 1.0
[reload_layers]
snd_1_layer = "audio/reload", 0.8, 0.1
[empty_layers]
"#
            .into(),
        }]);
        let sounds = WeaponSounds::load(&config, "weapon", None);
        assert_eq!(
            sounds.layers["snd_reload"][0][0],
            Sample {
                path: "audio/reload".into(),
                volume: 0.8,
                delay: 0.1,
            }
        );
        assert!(!sounds.layers.contains_key("snd_reload_empty"));
    }
}

impl HudWeaponController {
    pub(super) fn play_action(
        &mut self,
        aud: &mut AudioManager,
        key: &str,
        pos: [f32; 3],
        velocity: [f32; 3],
    ) {
        let Some(op) = self.active_weapon().operation.as_ref() else {
            return;
        };
        let sounds = op.sounds.clone();
        let key = if sounds.layers.contains_key(key) {
            key
        } else {
            match key {
                "snd_reload_empty" | "snd_reload_misfire" => "snd_reload",
                _ => key,
            }
        };
        sounds.play(aud, key, pos, velocity, true, &mut self.sound_random);
    }
    pub(crate) fn play_report(
        &mut self,
        aud: &mut AudioManager,
        spec: &WeaponSpec,
        pos: [f32; 3],
        velocity: [f32; 3],
        hud: bool,
    ) -> f32 {
        if let Some(op) = &spec.operation {
            let key = if op.grenade_mode {
                "snd_shoot_grenade"
            } else if op.silenced && op.sounds.layers.contains_key("snd_silncer_shot") {
                "snd_silncer_shot"
            } else {
                "snd_shoot"
            };
            op.sounds
                .play(aud, key, pos, velocity, hud, &mut self.sound_random)
        } else {
            aud.play_weapon_fire_3d(&spec.shoot_sound, pos, velocity);
            0.
        }
    }
}

#[path = "../../test_support/stock_overlay.rs"]
mod stock_overlay;

use xray_formats::vfs_bridge::load_system_ltx_from_vfs;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (_guard, vfs) = stock_overlay::StockOverlay::mount(
        std::env::var_os("XRAY_ANOMALY_ROOT").expect("XRAY_ANOMALY_ROOT"),
    )?;
    let settings = load_system_ltx_from_vfs(&vfs)?;

    for arg in std::env::args().skip(1){
        if arg=="stationary" {
            println!("{}",vfs.read_to_string_lossy("configs/models/weapons/mounted_wpn_pkm.ltx")?);
            for section in ["stationary_mgun","yantar_deployable_mgun"] {
                for key in ["unlimited_ammo","overheat_enabled","ammo_class","ammo_mag_size","ammo_elapsed","reload_consume","snd_reload","on_before_use","reload_time","use_ammo"]{
                    println!("{section} {key} {:?}",settings.read_str(section,key));
                }
                let visual = settings.read_str(section,"visual").unwrap();
                let bytes=vfs.read_bytes(&format!("meshes/{visual}"))?;
                let model=xray_formats::ogf::OgfModel::parse(&bytes)?;
                if let Some(s)=model.skeleton {
                    for (b,t) in s.bones.iter().zip(s.compute_bind_pose_matrices().unwrap()) {
                        if b.name.starts_with("bone_"){println!("{} {:?} {:?}",b.name,t.model_bind,b.ik.as_ref().map(|ik|ik.ik_data.limits.map(|l|l.limit)));}
                    }
                    println!("user {:?} {:?}",s.user_data,s.bones.iter().map(|b|&b.name).collect::<Vec<_>>());}
                let src=String::from_utf8_lossy(&bytes);
                println!("{} bytes {:?}", bytes.len(),src.split('\0').filter(|l|l.contains("ltx")).collect::<Vec<_>>());
                for line in src.split('\0').filter(|l|l.contains("mounted_weapon_definition")){println!("{line}");}
            }
            let spawn=xray_formats::vfs_bridge::load_all_spawn_from_vfs(&vfs,"all")?;
            for v in &spawn.spawns{
                if v.spawn.section.contains("mgun") || settings.read_str(&v.spawn.section,"class")==Some("W_STMGUN"){
                    println!("SPAWN {} {} {:?} {:?} {:?}",v.spawn_id,v.spawn.section,v.spawn.position,v.spawn.decode_stationary_mgun_state(),v.update_packet);
                }
            }
        } else if arg=="util" {
            for path in vfs.list_files("scripts")? {
                if !path.ends_with(".script"){continue}
                let s=vfs.read_to_string_lossy(&path)?;
                for line in s.lines().filter(|l|["wpn_upd","dynamo_hand","stationary_mgun","yantar_deployable_mgun"].iter().any(|k|l.contains(k))) {
                    println!("{} {}",path,line);
                }
            }
        } else if arg=="difficulty" {println!("{}",vfs.read_to_string_lossy("configs/plugins/difficulty.ltx")?);} else if arg=="weapon_fx" {
            let lib=xray_formats::vfs_bridge::load_particles_from_vfs(&vfs)?;
            let mut names=std::collections::BTreeSet::new();
            for n in settings.sections.keys().filter(|n|!n.starts_with("mp_") && settings.read_str(n,"class").is_some_and(|s|s.starts_with("WP_")||s.starts_with("G_"))){
                for k in ["shell_particles","flame_particles","smoke_particles","explode_particles","silencer_smoke_particles","silencer_flame_particles","grenade_flame_particles"]{
                    if let Some(name)=settings.read_str(n,k){names.insert(name);}
                }
            }
            println!("{} original references",names.len());
            for n in [r"weapons\fake_shells",r"weapons\545x39",r"weapons\9x18"]{
                println!("{:?}",lib.find_group(n));
                let emit=|name:&str|if let Some(e)=lib.find_effect(name){println!("E {name} {:?} {:?} {} {:?}",e.shader,e.texture,e.max_particles,e.time_limit);println!("{:?}",e.actions.iter().find(|a|format!("{a:?}").contains("Source")));};
                emit(n);
                if let Some(g)=lib.find_group(n){for i in &g.effects{emit(&i.effect_name);}}
            }
            for n in ["pfx_smoke_b","pfx_dist5","pfx_bubble","pfx_dist7","pfx_dist9","pfx_synus"]{println!("{n} {}",vfs.exists(&format!(r"textures\pfx\{n}.dds")));}
            for n in names {
                if lib.find_effect(n).is_none() && lib.find_group(n).is_none(){println!("MISSING {n}");}
            }
            for n in ["wpn_pm","wpn_ak74","wpn_groza","wpn_mp133","wpn_ak74_1p29"] {
                let hud=settings.read_str(n,"hud").unwrap();
                println!("{n} {hud}");
                for k in ["fire_bone","fire_point","shell_point","shell_bone","light_disabled","light_color","light_range","light_var_color","light_var_range","light_time","silencer_light_color","silencer_light_range","silencer_light_time"]{
                    if let Some(x)=settings.read_str(hud,k).or_else(||settings.read_str(n,k)){print!("{k}={x} ");}
                }
                println!();
            }
        } else if arg=="particles" {
            let lib=xray_formats::vfs_bridge::load_particles_from_vfs(&vfs)?;
            println!("{} effects {} groups",lib.effects.len(),lib.groups.len());
            for n in ["wpn_pm","wpn_ak74","wpn_groza","grenade_f1","grenade_smoke","wpn_rpg7_missile","wpn_fake_missile"]{
                for k in ["shell_particles","flame_particles","smoke_particles","explode_particles","silencer_smoke_particles","silencer_flame_particles","grenade_flame_particles"]{
                    let Some(name)=settings.read_str(n,k) else {continue};
                    let e=lib.effects.iter().find(|e|e.name==name);
                    let g=lib.groups.iter().find(|g|g.name==name);
                    println!("{n} {k} = {name} {:?} {:?}",e.map(|e|(&e.shader,&e.texture,e.time_limit,e.max_particles)),g.map(|g|(g.time_limit,g.effects.len())));
                }
            }
            println!("{:?}",lib.groups.iter().find(|g|g.name==r"weapons\generic_weapon05"));
            println!("{:?}",lib.effects.iter().filter(|e|e.name.contains("weapons")).map(|e|&e.shader).collect::<std::collections::BTreeSet<_>>());
        } else if arg.ends_with(".script"){
            println!("{}",vfs.read_to_string_lossy(&arg)?);
        } else if arg=="kits" {
            for (name,_sect) in &settings.sections {
                if settings.read_str(name,"repair_min_condition").is_some() || ["wpn_pm","wpn_mp133","wpn_ak74","wpn_akm","wpn_knife"].contains(&name.as_str()) {
                    print!("{} ",name);
                    for k in ["class","repair_min_condition","repair_max_condition","repair_only","repair_type","max_uses","use_condition","repair_parts_multi","repair_parts_match","repair_add_condition","kind","use1_functor","use1_action","use2_action","use3_action"]{
                        if let Some(v)=settings.read_str(name,k){print!("{k}={v} ");}
                    }
                    println!();
                }
            }
        } else {println!("{:?}",settings.sections.get(&arg));}
    }
    Ok(())
}

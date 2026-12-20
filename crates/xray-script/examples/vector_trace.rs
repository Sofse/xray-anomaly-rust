#[path = "../../test_support/stock_overlay.rs"]
mod stock_overlay;

use std::io::{self, BufRead};
use std::sync::Arc;
use xray_script::ScriptEngine;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (_overlay, vfs) = stock_overlay::StockOverlay::mount(std::env::var("XRAY_ANOMALY_ROOT")?)?;
    let mut engine = ScriptEngine::new_anomaly()?;
    engine.attach_vfs(Arc::new(vfs));
    engine.bootstrap_anomaly("-fsltx vector_trace")?;
    engine.load_anomaly_namespace("psi_storm_manager")?;
    engine.execute(br#"
        function trace_vectors(x,y,z,u,v,w)
            local a,b = vector():set(x,y,z),vector():set(u,v,w)
            local n = vector():set(a):normalize()
            local m = vector():set(a):normalize_safe(b)
            local c = vector():crossproduct(a,b)
            local hp = vector():setHP(a:getH(),a:getP())
            local d = psi_storm_manager.distance_3d(a,b)
            log(string.format("%.9g %.9g %.9g %.9g %.9g %.9g %.9g %.9g %.9g %.9g %.9g %.9g %.9g %.9g %.9g %.9g %.9g %.9g %.9g %.9g",
                d, a:distance_to_sqr(b), a:distance_to_xz(b), a:distance_to_xz_sqr(b),
                a:dotproduct(b), a:magnitude(), a:getH(), a:getP(), n.x,n.y,n.z,m.x,m.y,m.z,c.x,c.y,c.z,hp.x,hp.y,hp.z))
        end
    "#, "@vector_trace")?;
    engine.take_logs();
    for line in io::stdin().lock().lines() {
        let values = line?
            .split_whitespace()
            .map(str::parse::<f32>)
            .collect::<Result<Vec<_>, _>>()?;
        if values.len() != 6 || values.iter().any(|v| !v.is_finite()) {
            return Err("expected six finite coordinates".into());
        }
        let args = values
            .iter()
            .map(|v| v.to_string())
            .collect::<Vec<_>>()
            .join(",");
        engine.execute(format!("trace_vectors({args})").as_bytes(), "@input")?;
        let logs = engine.take_logs();
        if logs.len() != 1 {
            return Err(format!("unexpected trace: {logs:?}").into());
        }
        println!("{}", logs[0]);
    }
    Ok(())
}

#[path = "../../test_support/stock_overlay.rs"]
mod stock_overlay;

use std::sync::Arc;
use xray_script::ScriptEngine;

#[test]
#[ignore = "requires XRAY_ANOMALY_ROOT"]
fn stock_vector_consumers() -> Result<(), Box<dyn std::error::Error>> {
    let (_overlay, vfs) = stock_overlay::StockOverlay::mount(std::env::var("XRAY_ANOMALY_ROOT")?)?;
    let mut engine = ScriptEngine::new_anomaly()?;
    engine.attach_vfs(Arc::new(vfs));
    engine.bootstrap_anomaly("-fsltx vectors")?;
    engine.load_anomaly_namespace("utils_data")?;
    engine.load_anomaly_namespace("psi_storm_manager")?;
    engine.execute(
        br#"
        local a,b = vector():set(3,0,0), vector():set(0,4,0)
        assert(psi_storm_manager.distance_3d(a,b)==5)
        assert(math.abs(utils_data.angle_diff(a,b)-90)<0.001)
        assert(a.x==1 and b.y==1)
        assert(a:normalize_safe(b)==a and a.y==1)
        assert(a:normalize(vector())==a and a.y==1)
        local east, north = vector():set(1,0,0), vector():set(0,0,1)
        assert(utils_data.angle_left(east,north))
        assert(not utils_data.angle_left_xz(north,east))
        assert(east:setHP(0,0)==east and east.z==1)
        assert(not pcall(function() a:distance_to(1) end))
    "#,
        "@stock_vectors",
    )?;
    Ok(())
}

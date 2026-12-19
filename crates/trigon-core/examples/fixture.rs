//! Generate the four editable fixture documents together in a fresh directory.
use serde_json::json;
use std::path::PathBuf;
use trigon_core::Core;

fn main() -> Result<(), String> {
    let dir = PathBuf::from(std::env::args_os().nth(1).ok_or("supply a new output directory")?);
    std::fs::create_dir(&dir).map_err(|e| e.to_string())?;
    std::env::set_current_dir(dir).map_err(|e| e.to_string())?;
    let corners = [(-38, -18), (38, -18), (38, 18), (-38, 18)];
    let mut plate = Core::default();
    plate.execute("sketch.create", &json!({"plane":"XY","name":"Mounting pattern"}))?;
    plate.execute("sketch.rectangle.two_point", &json!({"p0":[-50,-30],"p1":[50,30]}))?;
    plate.execute("sketch.circle.center", &json!({"center":[0,0],"radius":15}))?;
    for (x, y) in corners {
        plate.execute("sketch.circle.center", &json!({"center":[x,y],"radius":4.2}))?;
    }
    plate.execute("sketch.finish", &json!({}))?;
    plate.execute("solid.extrude", &json!({"distance":6,"profiles":[{"point":[25,0]}],"operation":"new","body_name":"Plate"}))?;
    plate.set_look(&json!({"assign":{"body":"Plate","material":"aluminium-bead-blasted"}}))?;
    plate.save("Fixture Plate.trigon")?;

    let mut spacer = Core::default();
    spacer.execute("sketch.create", &json!({"plane":"XY","name":"Sleeve"}))?;
    for radius in [8.0, 4.2] {
        spacer.execute("sketch.circle.center", &json!({"center":[0,0],"radius":radius}))?;
    }
    spacer.execute("sketch.finish", &json!({}))?;
    spacer.execute("solid.extrude", &json!({"distance":12,"profiles":[{"point":[6,0]}],"operation":"new","body_name":"Spacer"}))?;
    spacer.set_look(&json!({"assign":{"body":"Spacer","material":"brass"}}))?;
    spacer.save("Fixture Spacer.trigon")?;

    let mut pin = Core::default();
    pin.execute("solid.cylinder", &json!({"radius":4,"height":18,"operation":"new","body_name":"Pin"}))?;
    pin.execute("solid.cylinder", &json!({"radius":7,"height":3,"base":[0,0,18],"operation":"join","targets":["Pin"]}))?;
    pin.execute("sketch.create", &json!({"plane":"XY","offset":21,"name":"Socket"}))?;
    pin.execute("sketch.polygon.inscribed", &json!({"center":[0,0],"radius":3,"sides":6}))?;
    pin.execute("sketch.finish", &json!({}))?;
    pin.execute("solid.extrude", &json!({"distance":2,"direction":"negative","profiles":"all","operation":"cut","targets":["Pin"]}))?;
    pin.save("Fixture Pin.trigon")?;

    let mut fixture = Core::default();
    for (name, x, y, z) in std::iter::once(("Plate", 0, 0, 0)).chain(corners.into_iter().flat_map(|(x, y)| [("Spacer", x, y, 6), ("Pin", x, y, 0)])) {
        let path = format!("Fixture {name}.trigon");
        fixture.execute("component.insert_design", &json!({"path":path,"translate":[x,y,z],"structure":true,"reuse":true}))?;
    }
    fixture.save("Fixture Assembly.trigon")?;
    Ok(())
}

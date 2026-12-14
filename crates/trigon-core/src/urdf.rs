//! URDF robots in (ROS's Unified Robot Description Format): each link becomes a component of
//! its visual geometry (boxes, cylinders, spheres and meshes), placed by the joints' frames at
//! their zero positions, and each joint a Trigon joint between them, made where the parts are,
//! with its limits; the root link is grounded. Then the robot moves with Drive Joint and runs
//! in the Robotics workspace's simulation.
//!
//! Units: URDF is in metres and radians; the design in millimetres and degrees. Inertial
//! properties are not read (the engine takes mass from the geometry and its material); collision
//! geometry is not read (the visual geometry is the part).

use roxmltree::{Document, Node};

/// A rigid transform, rows of a 4 × 4 matrix (millimetres).
pub(crate) type Frame = [[f64; 4]; 4];

pub(crate) const IDENTITY: Frame = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Geometry {
    /// Sizes along x, y, z (mm), centred on the frame.
    Box([f64; 3]),
    /// Along z, centred on the frame (mm).
    Cylinder {
        radius: f64,
        length: f64,
    },
    Sphere {
        radius: f64,
    },
    /// A mesh file (as written in the URDF) and its scale.
    Mesh {
        file: String,
        scale: [f64; 3],
    },
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Visual {
    pub origin: Frame,
    pub geometry: Geometry,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Link {
    pub name: String,
    pub visuals: Vec<Visual>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Joint {
    pub name: String,
    /// revolute, continuous, prismatic, fixed, planar or floating.
    pub kind: String,
    pub parent: String,
    pub child: String,
    /// The child link's frame in the parent link's, at the joint's zero position.
    pub origin: Frame,
    /// In the joint's frame (unit length).
    pub axis: [f64; 3],
    /// Lower and upper, in radians (revolute) or metres (prismatic).
    pub limit: Option<(f64, f64)>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Robot {
    pub name: String,
    pub links: Vec<Link>,
    pub joints: Vec<Joint>,
}

/// Most links and joints one robot may have (a guard against a hostile file).
const MAX_PARTS: usize = 1000;

fn numbers(text: Option<&str>, n: usize, what: &str) -> Result<Vec<f64>, String> {
    let Some(text) = text else { return Ok(vec![0.0; n]) };
    let v: Vec<f64> =
        text.split_whitespace().map(str::parse::<f64>).collect::<Result<_, _>>().map_err(|_| format!("{what}: `{text}` is not {n} numbers"))?;
    if v.len() != n || v.iter().any(|x| !x.is_finite()) {
        return Err(format!("{what}: `{text}` is not {n} numbers"));
    }
    Ok(v)
}

fn attr(node: Node, name: &str, what: &str) -> Result<f64, String> {
    let text = node.attribute(name).ok_or_else(|| format!("{what} has no {name}"))?;
    text.trim().parse::<f64>().ok().filter(|v| v.is_finite()).ok_or_else(|| format!("{what}: {name} `{text}` is not a number"))
}

/// An `<origin xyz rpy>` as a frame (millimetres): roll about x, pitch about y, yaw about z,
/// in that order about the fixed axes (R = Rz·Ry·Rx).
fn origin(node: Option<Node>, what: &str) -> Result<Frame, String> {
    let Some(node) = node else { return Ok(IDENTITY) };
    let xyz = numbers(node.attribute("xyz"), 3, what)?;
    let rpy = numbers(node.attribute("rpy"), 3, what)?;
    let (sr, cr) = rpy[0].sin_cos();
    let (sp, cp) = rpy[1].sin_cos();
    let (sy, cy) = rpy[2].sin_cos();
    Ok([
        [cy * cp, cy * sp * sr - sy * cr, cy * sp * cr + sy * sr, xyz[0] * 1000.0],
        [sy * cp, sy * sp * sr + cy * cr, sy * sp * cr - cy * sr, xyz[1] * 1000.0],
        [-sp, cp * sr, cp * cr, xyz[2] * 1000.0],
        [0.0, 0.0, 0.0, 1.0],
    ])
}

fn child<'a, 'i>(node: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    node.children().find(|c| c.has_tag_name(name))
}

/// The robot a URDF file describes, or why it can't be read.
pub(crate) fn parse(text: &str) -> Result<Robot, String> {
    let doc = Document::parse(text).map_err(|e| format!("not a URDF file: {e}"))?;
    let robot = doc.root_element();
    if !robot.has_tag_name("robot") {
        return Err("not a URDF file: it has no <robot>".into());
    }
    let mut links = Vec::new();
    for l in robot.children().filter(|c| c.has_tag_name("link")) {
        let name = l.attribute("name").ok_or("a link has no name")?.to_string();
        let mut visuals = Vec::new();
        for v in l.children().filter(|c| c.has_tag_name("visual")) {
            let what = format!("link {name}'s visual");
            let Some(g) = child(v, "geometry").and_then(|g| g.children().find(Node::is_element)) else { continue };
            let geometry = match g.tag_name().name() {
                "box" => {
                    let s = numbers(g.attribute("size"), 3, &what)?;
                    Geometry::Box([s[0] * 1000.0, s[1] * 1000.0, s[2] * 1000.0])
                }
                "cylinder" => Geometry::Cylinder { radius: attr(g, "radius", &what)? * 1000.0, length: attr(g, "length", &what)? * 1000.0 },
                "sphere" => Geometry::Sphere { radius: attr(g, "radius", &what)? * 1000.0 },
                "mesh" => Geometry::Mesh {
                    file: g.attribute("filename").ok_or_else(|| format!("{what}: a mesh has no filename"))?.to_string(),
                    scale: match g.attribute("scale") {
                        None => [1.0; 3],
                        Some(s) => {
                            let v = numbers(Some(s), 3, &what)?;
                            [v[0], v[1], v[2]]
                        }
                    },
                },
                other => return Err(format!("{what}: <{other}> is not a URDF geometry")),
            };
            visuals.push(Visual { origin: origin(child(v, "origin"), &what)?, geometry });
        }
        links.push(Link { name, visuals });
    }
    let mut joints = Vec::new();
    for j in robot.children().filter(|c| c.has_tag_name("joint")) {
        let name = j.attribute("name").ok_or("a joint has no name")?.to_string();
        let what = format!("joint {name}");
        let link = |tag: &str| child(j, tag).and_then(|n| n.attribute("link")).map(str::to_owned).ok_or_else(|| format!("{what} has no {tag} link"));
        let axis = numbers(child(j, "axis").and_then(|a| a.attribute("xyz")).or(Some("1 0 0")), 3, &what)?;
        let len = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt();
        if len < 1e-12 {
            return Err(format!("{what}: its axis has no direction"));
        }
        let kind = j.attribute("type").ok_or_else(|| format!("{what} has no type"))?.to_string();
        let limit = match child(j, "limit") {
            Some(l) if kind == "revolute" || kind == "prismatic" => {
                Some((attr(l, "lower", &what).unwrap_or(0.0), attr(l, "upper", &what).unwrap_or(0.0)))
            }
            _ => None,
        };
        joints.push(Joint {
            name,
            kind,
            parent: link("parent")?,
            child: link("child")?,
            origin: origin(child(j, "origin"), &what)?,
            axis: [axis[0] / len, axis[1] / len, axis[2] / len],
            limit,
        });
    }
    if links.is_empty() {
        return Err("the robot has no links".into());
    }
    if links.len() > MAX_PARTS || joints.len() > MAX_PARTS {
        return Err(format!("the robot has more than {MAX_PARTS} links or joints"));
    }
    Ok(Robot { name: robot.attribute("name").unwrap_or("Robot").to_string(), links, joints })
}

pub(crate) fn mul(a: &Frame, b: &Frame) -> Frame {
    let mut m = [[0.0; 4]; 4];
    for (i, row) in m.iter_mut().enumerate() {
        for (j, cell) in row.iter_mut().enumerate() {
            *cell = (0..4).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    m
}

/// Each link's frame in the world at every joint's zero position, from the root (the one link
/// no joint has as its child), with the root's name; or why the links are not one tree.
pub(crate) fn world_frames(robot: &Robot) -> Result<(String, std::collections::HashMap<String, Frame>), String> {
    let children: std::collections::HashSet<&str> = robot.joints.iter().map(|j| j.child.as_str()).collect();
    let roots: Vec<&Link> = robot.links.iter().filter(|l| !children.contains(l.name.as_str())).collect();
    let [root] = roots[..] else {
        return Err(format!("a robot is one tree of links from one root; this has {} roots", roots.len()));
    };
    let mut frames = std::collections::HashMap::new();
    frames.insert(root.name.clone(), IDENTITY);
    // Breadth first, each joint once its parent is placed (at most once per joint and pass).
    for _ in 0..robot.joints.len() {
        let mut placed = false;
        for j in &robot.joints {
            if frames.contains_key(&j.child) {
                continue;
            }
            if let Some(parent) = frames.get(&j.parent).copied() {
                frames.insert(j.child.clone(), mul(&parent, &j.origin));
                placed = true;
            }
        }
        if !placed {
            break;
        }
    }
    if let Some(l) = robot.links.iter().find(|l| !frames.contains_key(&l.name)) {
        return Err(format!("link {} is not joined to the robot's root", l.name));
    }
    Ok((root.name.clone(), frames))
}

/// The 3 × 4 rows of a frame, as `solid.move` and `occurrence.move` take a matrix.
pub(crate) fn rows(m: &Frame) -> Vec<Vec<f64>> {
    m.iter().take(3).map(|r| r.to_vec()).collect()
}

/// A direction in the frame turned into the world.
pub(crate) fn turn(m: &Frame, v: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|i| m[i][0] * v[0] + m[i][1] * v[1] + m[i][2] * v[2])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origins_turn_roll_pitch_yaw_about_the_fixed_axes() -> Result<(), String> {
        // A quarter yaw takes x to y; with the frame 1 m along x.
        let doc = Document::parse(r#"<origin xyz="1 0 0" rpy="0 0 1.5707963267948966"/>"#).map_err(|e| e.to_string())?;
        let m = origin(Some(doc.root_element()), "test")?;
        let x = turn(&m, [1.0, 0.0, 0.0]);
        if (x[1] - 1.0).abs() > 1e-12 || x[0].abs() > 1e-12 || (m[0][3] - 1000.0).abs() > 1e-9 {
            return Err(format!("{m:?}"));
        }
        // Roll then pitch: x stays x under roll, then a quarter pitch takes x to -z.
        let doc = Document::parse(r#"<origin rpy="0.3 1.5707963267948966 0"/>"#).map_err(|e| e.to_string())?;
        let m = origin(Some(doc.root_element()), "test")?;
        let x = turn(&m, [1.0, 0.0, 0.0]);
        if (x[2] + 1.0).abs() > 1e-12 { Err(format!("{x:?}")) } else { Ok(()) }
    }

    #[test]
    fn broken_robots_say_why() {
        assert!(parse("<robot/>").is_err_and(|e| e.contains("no links")));
        assert!(parse("<model/>").is_err_and(|e| e.contains("no <robot>")));
        assert!(
            parse(r#"<robot><link name="a"><visual><geometry><box size="1 2"/></geometry></visual></link></robot>"#)
                .is_err_and(|e| e.contains("3 numbers"))
        );
        let two_roots = parse(r#"<robot><link name="a"/><link name="b"/></robot>"#).and_then(|r| world_frames(&r).map(|_| ()));
        assert!(two_roots.is_err_and(|e| e.contains("2 roots")));
    }
}

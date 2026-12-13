import SwiftUI
import simd

/// Graphite and liquid glass, as trigon.sh: neutral greys with no colour cast, the chrome
/// as glass panes over the model, and a silver accent instead of a hue.
enum Theme {
    /// The graphite of Trigon's icon tile, #28282D.
    static let graphite = Color(red: 40 / 255, green: 40 / 255, blue: 45 / 255)
    static let bar = graphite
    static let ribbon = Color.clear
    static let panel = Color.clear
    static let field = Color.white.opacity(0.08)
    static let border = Color.white.opacity(0.12)
    static let text = Color(white: 0.93)
    static let dim = Color(white: 0.60)
    static let accent = Color(white: 0.82)
    static let ok = Color(white: 0.88)
}

extension View {
    /// A pane of Liquid Glass (a graphite material before iPadOS and macOS 26).
    @ViewBuilder func glassPane(_ radius: CGFloat = 14) -> some View {
        if #available(iOS 26, macOS 26, *) {
            self.glassEffect(.regular.tint(Theme.graphite.opacity(0.72)), in: RoundedRectangle(cornerRadius: radius))
        } else {
            self.background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: radius))
                .background(Theme.graphite.opacity(0.75), in: RoundedRectangle(cornerRadius: radius))
                .overlay(RoundedRectangle(cornerRadius: radius).stroke(Color.white.opacity(0.12)))
        }
    }
}

/// What a command's selection field takes.
enum Accepts: Equatable {
    case faces, edges, profiles, faceOrPlane, bodies
}

/// A modelling command as SolidCraft runs it: chosen from the ribbon, it opens its dialog on the
/// right; picks in the viewport fill its selection field; OK runs it in the engine.
enum ModelCommand: String, CaseIterable, Identifiable {
    case sketch = "New Sketch", extrude = "Extrude", revolve = "Revolve", hole = "Hole"
    case box = "Box", cylinder = "Cylinder", sphere = "Sphere"
    case fillet = "Fillet", chamfer = "Chamfer", shell = "Shell", pressPull = "Press Pull"
    case move = "Move / Copy", mirror = "Mirror", pattern = "Pattern"
    case parameters = "Parameters", offsetPlane = "Offset Plane"

    var id: String { rawValue }

    /// SolidCraft's icon (imported as `sc_<name>`).
    var icon: String {
        switch self {
        case .sketch: "sc_new"
        case .extrude: "sc_extrude"
        case .revolve: "sc_revolve"
        case .hole: "sc_hole"
        case .box: "sc_box"
        case .cylinder: "sc_cylinder"
        case .sphere: "sc_sphere"
        case .fillet: "sc_fillet"
        case .chamfer: "sc_chamfer"
        case .shell: "sc_shell"
        case .pressPull: "sc_presspull"
        case .move: "sc_move"
        case .mirror: "sc_mirror"
        case .pattern: "sc_pattern"
        case .parameters: "sc_params"
        case .offsetPlane: "sc_plane"
        }
    }

    /// What the dialog's selection field takes, if it has one.
    var accepts: Accepts? {
        switch self {
        case .sketch: .faceOrPlane
        case .extrude, .revolve: .profiles
        case .fillet, .chamfer: .edges
        case .shell, .pressPull, .hole: .faces
        case .mirror, .pattern, .move: .bodies
        case .offsetPlane: .faceOrPlane
        default: nil
        }
    }

    var selectionLabel: String {
        switch accepts {
        case .faces: self == .shell ? "Faces to remove" : "Face"
        case .edges: "Edges"
        case .profiles: "Profiles"
        case .faceOrPlane: self == .offsetPlane ? "Face" : "Plane or face"
        case .bodies: "Bodies"
        case nil: ""
        }
    }

    /// Whether the native app runs it yet (the rest show in the ribbon, dimmed).
    var available: Bool {
        switch self {
        case .parameters: false
        default: true
        }
    }

    /// The dialog's values: name, default, unit.
    var values: [(String, Double, String)] {
        switch self {
        case .extrude: [("Distance", 10, "mm")]
        case .hole: [("Diameter", 5, "mm"), ("Depth", 10, "mm")]
        case .box: [("Length", 40, "mm"), ("Width", 30, "mm"), ("Height", 20, "mm")]
        case .cylinder: [("Radius", 15, "mm"), ("Height", 30, "mm")]
        case .sphere: [("Radius", 15, "mm")]
        case .fillet: [("Radius", 2, "mm")]
        case .chamfer: [("Distance", 1, "mm")]
        case .shell: [("Thickness", 2, "mm")]
        case .pressPull: [("Distance", 5, "mm")]
        case .revolve: [("Angle", 360, "deg")]
        case .pattern: [("Count", 4, ""), ("Spacing", 20, "mm"), ("Angle", 360, "deg")]
        case .move: [("X", 0, "mm"), ("Y", 0, "mm"), ("Z", 10, "mm"), ("Turn", 0, "deg")]
        case .offsetPlane: [("Offset", 10, "mm")]
        default: []
        }
    }

    /// The dialog's choices: key, label, options (tag, title); the first option is the default.
    var choices: [(String, String, [(String, String)])] {
        let world = [("X", "X"), ("Y", "Y"), ("Z", "Z")]
        let planes = [("XY", "XY"), ("XZ", "XZ"), ("YZ", "YZ")]
        switch self {
        case .revolve: return [("axis", "Axis", [("x", "Sketch X"), ("y", "Sketch Y")] + world)]
        case .mirror: return [("plane", "Plane", planes)]
        case .pattern: return [("type", "Type", [("rectangular", "Linear"), ("circular", "Circular")]), ("axis", "Axis", world)]
        case .move: return [("mode", "Mode", [("move", "Move"), ("copy", "Copy")])]
        case .offsetPlane: return [("base", "Base", planes)]
        default: return []
        }
    }

    /// Whether the dialog offers New Body / Join / Cut.
    var hasOperation: Bool { [.extrude, .revolve, .box, .cylinder, .sphere].contains(self) }
}

/// A command's dialog in progress: its picks and values, and the engine command OK runs.
struct CommandDialog: Equatable {
    var command: ModelCommand
    var picks: [Pick] = []
    var profiles: Set<Int> = []
    var values: [String: Double]
    var operation = "new"
    var choices: [String: String]
    /// The sketch an Extrude takes its profiles from.
    var sketch: String?

    init(_ command: ModelCommand, sketch: String? = nil) {
        self.command = command
        self.sketch = sketch
        values = Dictionary(uniqueKeysWithValues: command.values.map { ($0.0, $0.1) })
        choices = Dictionary(uniqueKeysWithValues: command.choices.compactMap { c in c.2.first.map { (c.0, $0.0) } })
    }

    /// Whether a pick goes into this dialog's selection field.
    func takes(_ pick: Pick) -> Bool {
        switch command.accepts {
        case .faces, .faceOrPlane: pick.kind == .face
        case .edges: pick.kind == .edge
        case .bodies: pick.kind == .face || pick.kind == .edge
        default: false
        }
    }

    /// A tap on something the field takes adds it, or removes it when it is in already; a
    /// single-pick field (one face) takes the new one instead.
    mutating func toggle(_ pick: Pick) {
        guard takes(pick) else { return }
        if command.accepts == .bodies {
            // A body is picked by any of its faces or edges; picking it again leaves it out.
            if let i = picks.firstIndex(where: { $0.body == pick.body }) { picks.remove(at: i) } else { picks.append(pick) }
            return
        }
        if let i = picks.firstIndex(where: { $0.kind == pick.kind && $0.body == pick.body && $0.index == pick.index }) {
            picks.remove(at: i)
        } else if [.pressPull, .hole, .sketch, .offsetPlane].contains(command) {
            picks = [pick]
        } else {
            picks.append(pick)
        }
    }

    /// The engine command OK runs, or nil while something it needs is missing.
    func engineCommand(bodies: [Int: String], profilePoints: [SIMD2<Double>]) -> (String, [String: Any])? {
        let v = { (k: String) in values[k] ?? 0 }
        let choice = { (k: String) in choices[k] ?? "" }
        let names = picks.compactMap { bodies[$0.body] }
        func point(_ p: Pick) -> [Double] { [p.point.x, p.point.y, p.point.z] }
        func edge(_ p: Pick) -> [String: Any]? { bodies[p.body].map { ["body": $0, "index": p.index] } }
        switch command {
        case .sketch:
            if let f = picks.first { return ("sketch.create", ["plane": ["face": point(f)]]) }
            return ("sketch.create", ["plane": "XY"])
        case .extrude:
            guard let sketch else { return nil }
            var p: [String: Any] = ["sketch": sketch, "distance": v("Distance"), "operation": operation]
            let chosen = profiles.sorted().filter { $0 < profilePoints.count }.map { profilePoints[$0] }
            if !chosen.isEmpty { p["profiles"] = chosen.map { ["point": [$0.x, $0.y]] } }
            return ("solid.extrude", p)
        case .hole:
            guard let f = picks.first else { return nil }
            return ("solid.hole", ["position": point(f), "diameter": v("Diameter"), "depth": v("Depth")])
        case .revolve:
            guard let sketch else { return nil }
            var p: [String: Any] = ["sketch": sketch, "axis": choice("axis"), "angle": "\(v("Angle")) deg", "operation": operation]
            let chosen = profiles.sorted().filter { $0 < profilePoints.count }.map { profilePoints[$0] }
            if !chosen.isEmpty { p["profiles"] = chosen.map { ["point": [$0.x, $0.y]] } }
            return ("solid.revolve", p)
        case .mirror:
            guard !names.isEmpty else { return nil }
            return ("solid.mirror", ["bodies": names, "plane": choice("plane")])
        case .pattern:
            let count = Int(v("Count").rounded())
            guard !names.isEmpty, count >= 2 else { return nil }
            if choice("type") == "circular" {
                return ("solid.pattern.circular", ["bodies": names, "axis": choice("axis"), "count": count, "angle": "\(v("Angle")) deg"])
            }
            let dir: [Double] = switch choice("axis") { case "Y": [0, 1, 0]; case "Z": [0, 0, 1]; default: [1, 0, 0] }
            return ("solid.pattern.rectangular", ["bodies": names, "dir1": dir, "count1": count, "spacing1": v("Spacing")])
        case .move:
            guard !names.isEmpty else { return nil }
            var p: [String: Any] = ["bodies": names, "translate": [v("X"), v("Y"), v("Z")], "copy": choice("mode") == "copy"]
            if v("Turn") != 0 { p["axis"] = [0.0, 0.0, 1.0]; p["angle"] = "\(v("Turn")) deg" }
            return ("solid.move", p)
        case .offsetPlane:
            let base: Any = picks.first.map { ["face": point($0)] } ?? choice("base")
            return ("construct.plane.offset", ["base": base, "offset": v("Offset")])
        case .box:
            return ("solid.box", ["length": v("Length"), "width": v("Width"), "height": v("Height"), "operation": operation])
        case .cylinder:
            return ("solid.cylinder", ["radius": v("Radius"), "height": v("Height"), "operation": operation])
        case .sphere:
            return ("solid.sphere", ["radius": v("Radius"), "operation": operation])
        case .fillet, .chamfer:
            let edges = picks.compactMap(edge)
            guard !edges.isEmpty else { return nil }
            return command == .fillet ? ("solid.fillet", ["edges": edges, "radius": v("Radius")])
                : ("solid.chamfer", ["edges": edges, "distance": v("Distance")])
        case .shell:
            guard !picks.isEmpty else { return nil }
            return ("solid.shell", ["faces": picks.map(point), "thickness": v("Thickness")])
        case .pressPull:
            guard let f = picks.first else { return nil }
            return ("solid.press_pull", ["face": point(f), "distance": v("Distance")])
        default:
            return nil
        }
    }
}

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
            self.glassEffect(.regular.tint(Theme.graphite.opacity(0.45)), in: RoundedRectangle(cornerRadius: radius))
        } else {
            self.background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: radius))
                .background(Theme.graphite.opacity(0.55), in: RoundedRectangle(cornerRadius: radius))
                .overlay(RoundedRectangle(cornerRadius: radius).stroke(Color.white.opacity(0.12)))
        }
    }
}

/// What a command's selection field takes.
enum Accepts: Equatable {
    case faces, edges, profiles, faceOrPlane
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
        default: nil
        }
    }

    var selectionLabel: String {
        switch accepts {
        case .faces: self == .shell ? "Faces to remove" : "Face"
        case .edges: "Edges"
        case .profiles: "Profiles"
        case .faceOrPlane: "Plane or face"
        case nil: ""
        }
    }

    /// Whether the native app runs it yet (the rest show in the ribbon, dimmed).
    var available: Bool {
        switch self {
        case .move, .mirror, .pattern, .parameters, .offsetPlane, .revolve: false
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
        default: []
        }
    }
}

/// A command's dialog in progress: its picks and values, and the engine command OK runs.
struct CommandDialog: Equatable {
    var command: ModelCommand
    var picks: [Pick] = []
    var profiles: Set<Int> = []
    var values: [String: Double]
    var operation = "new"
    /// The sketch an Extrude takes its profiles from.
    var sketch: String?

    init(_ command: ModelCommand, sketch: String? = nil) {
        self.command = command
        self.sketch = sketch
        values = Dictionary(uniqueKeysWithValues: command.values.map { ($0.0, $0.1) })
    }

    /// Whether a pick goes into this dialog's selection field.
    func takes(_ pick: Pick) -> Bool {
        switch command.accepts {
        case .faces, .faceOrPlane: pick.kind == .face
        case .edges: pick.kind == .edge
        default: false
        }
    }

    /// A tap on something the field takes adds it, or removes it when it is in already; a
    /// single-pick field (one face) takes the new one instead.
    mutating func toggle(_ pick: Pick) {
        guard takes(pick) else { return }
        if let i = picks.firstIndex(where: { $0.kind == pick.kind && $0.body == pick.body && $0.index == pick.index }) {
            picks.remove(at: i)
        } else if command == .pressPull || command == .hole || command == .sketch {
            picks = [pick]
        } else {
            picks.append(pick)
        }
    }

    /// The engine command OK runs, or nil while something it needs is missing.
    func engineCommand(bodies: [Int: String], profilePoints: [SIMD2<Double>]) -> (String, [String: Any])? {
        let v = { (k: String) in values[k] ?? 0 }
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

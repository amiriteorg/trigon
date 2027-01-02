import SwiftUI
import simd
#if canImport(UIKit)
import UIKit
#else
import AppKit
#endif

/// Trigon dark (as it has always been), light, or as the system is set.
enum TrigonAppearance: String, CaseIterable, Identifiable {
    case dark, light, system
    var id: String { rawValue }
    var title: String { rawValue.capitalized }
    /// The colour scheme to ask for; nil: the system's own.
    var scheme: ColorScheme? {
        switch self {
        case .dark: .dark
        case .light: .light
        case .system: nil
        }
    }
}

extension TrigonAppearance {
    /// Sets every window of the app (the document browser's too) to this appearance.
    @MainActor func applyToWindows() {
        #if canImport(UIKit)
        let style: UIUserInterfaceStyle = switch self { case .dark: .dark; case .light: .light; case .system: .unspecified }
        for case let scene as UIWindowScene in UIApplication.shared.connectedScenes {
            for window in scene.windows { window.overrideUserInterfaceStyle = style }
        }
        #else
        NSApp.appearance = switch self { case .dark: NSAppearance(named: .darkAqua); case .light: NSAppearance(named: .aqua); case .system: nil }
        #endif
    }
}

extension Color {
    /// `light` in the light appearance, `dark` in the dark, resolved as the system draws.
    static func adaptive(light: Color, dark: Color) -> Color {
        #if canImport(UIKit)
        Color(UIColor { $0.userInterfaceStyle == .dark ? UIColor(dark) : UIColor(light) })
        #else
        Color(NSColor(name: nil) { $0.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua ? NSColor(dark) : NSColor(light) })
        #endif
    }
}

// MARK: Design System

/// Graphite and liquid glass, as trigon.sh: neutral greys with no colour cast, the chrome
/// as glass panes over the model, and a silver accent instead of a hue.
///
/// Single source of truth for Trigon's design system (see `docs/design-system.md`):
/// every panel, dialog, bar and overlay uses only `Theme` colours, `Theme.font(...)`,
/// `Theme.Space`, `Theme.Radius`, `Theme.Layout` and `Theme.Motion`. `DesignSystemTests`
/// fails the test suite if raw sizes or styles appear outside this block.
enum Theme {
    // MARK: Colours

    /// The graphite of Trigon's icon tile, #28282D.
    // Each colour in both appearances: the dark ones as Trigon has been, the light ones their
    // mirror (a pale graphite ground, near-black ink).
    static let graphite = Color.adaptive(light: Color(red: 0.95, green: 0.95, blue: 0.96), dark: Color(red: 40 / 255, green: 40 / 255, blue: 45 / 255))
    static let bar = graphite
    static let ribbon = Color.clear
    static let panel = Color.clear
    static let field = Color.adaptive(light: .black.opacity(0.06), dark: .white.opacity(0.08))
    static let border = Color.adaptive(light: .black.opacity(0.12), dark: .white.opacity(0.12))
    static let text = Color.adaptive(light: Color(white: 0.10), dark: Color(white: 0.93))
    static let dim = Color.adaptive(light: Color(white: 0.40), dark: Color(white: 0.60))
    static let accent = Color.adaptive(light: Color(white: 0.20), dark: Color(white: 0.82))
    static let ok = Color.adaptive(light: Color(white: 0.16), dark: Color(white: 0.88))
    /// What is on (a selected ribbon button, the active row): a step stronger than a field.
    static let selected = Color.adaptive(light: .black.opacity(0.10), dark: .white.opacity(0.18))
    /// A switch's knob.
    static let knob = Color.adaptive(light: .white, dark: Color(white: 0.92))
    /// Errors and destructive actions, the one colour that is not grey (a muted red).
    static let danger = Color(red: 0.898, green: 0.404, blue: 0.373)
    /// Continuous blue-to-red spectrum for simulation stress, displacement and temperature legends.
    static let scaleGradient = LinearGradient(
        colors: [
            Color(red: 0.10, green: 0.25, blue: 0.90),
            Color(red: 0.05, green: 0.75, blue: 0.95),
            Color(red: 0.20, green: 0.85, blue: 0.30),
            Color(red: 0.98, green: 0.85, blue: 0.15),
            Color(red: 0.90, green: 0.15, blue: 0.10),
        ],
        startPoint: .leading,
        endPoint: .trailing
    )

    // MARK: Type Scale

    /// Written type scale for every panel, dialog, bar and overlay.
    enum TypeScale: CGFloat, CaseIterable {
        /// Tiny format badges and disclosure chevrons (8 pt).
        case micro = 8
        /// Ribbon group captions, small markers and subtle icons (10 pt).
        case footnote = 10
        /// Section captions, helper text, units and secondary readouts (11 pt).
        case caption = 11
        /// Body text, form labels, inputs, rows, chips and pills (12 pt).
        case body = 12
        /// Panel/dialog headers, primary actions and featured readouts (13 pt).
        case title = 13
        /// App wordmark, sheet headers and medium symbols (15 pt).
        case heading = 15
        /// View cube faces and display labels (20 pt).
        case display = 20
        /// Hero preview and empty-state symbols (42 pt).
        case heroGlyph = 42
    }

    /// Returns a font from Trigon's written type scale.
    static func font(_ scale: TypeScale, weight: Font.Weight = .regular, monospacedDigits: Bool = false) -> Font {
        let base = Font.system(size: scale.rawValue, weight: weight)
        return monospacedDigits ? base.monospacedDigit() : base
    }

    // MARK: Spacing

    /// Written spacing and padding scale (2 pt rhythm).
    enum Space {
        /// Flush layout with no gap (0 pt).
        static let none: CGFloat = 0
        /// Hairline gap between tightly paired elements (2 pt).
        static let xxs: CGFloat = 2
        /// Tight icon-to-label gap and compact vertical pill padding (4 pt).
        static let xs: CGFloat = 4
        /// Field vertical padding and compact group spacing (6 pt).
        static let sm: CGFloat = 6
        /// Standard control spacing and inline padding (8 pt).
        static let md: CGFloat = 8
        /// Panel section/row spacing and control horizontal padding (10 pt).
        static let lg: CGFloat = 10
        /// Bar horizontal padding and relaxed section spacing (12 pt).
        static let xl: CGFloat = 12
        /// Standard right-hand panel and dialog inner padding (14 pt).
        static let panel: CGFloat = 14
        /// Sheet outer padding and wide pill horizontal padding (16 pt).
        static let xxl: CGFloat = 16
    }

    // MARK: Radii

    /// Written corner radii, concentric from floating panes inward to controls and fields.
    enum Radius {
        /// Text fields, pick boxes and inline tags (6 pt).
        static let field: CGFloat = 6
        /// Timeline chips, ribbon buttons and compact popovers (8 pt).
        static let chip: CGFloat = 8
        /// Segmented controls, toolbar pills and command ring buttons (10 pt).
        static let control: CGFloat = 10
        /// Floating panels, dialogs and the Browser (16 pt).
        static let pane: CGFloat = 16
        /// Large floating pill overlays and the View Cube frame (20 pt).
        static let pill: CGFloat = 20
    }

    /// Corner radii aliases kept for concise call sites.
    static let paneRadius: CGFloat = Radius.pane
    static let controlRadius: CGFloat = Radius.control
    static let chipRadius: CGFloat = Radius.chip

    // MARK: Icons

    /// Optical icon sizes for Trigon's single vector command family (`SCIcon`).
    /// Every command icon lives in a 64×64 viewBox normalised to a [4..60] optical box with
    /// canonical stroke weights (`W = 2.6`, `SK = 4.4`, `HALO = 7.6`) and Light + Dark variants.
    enum Icon {
        /// Browser folder disclosure chevrons (10 pt).
        static let disclosure: CGFloat = 10
        /// Browser tree rows, empty-design pills, View Cube home and history step icons (16 pt).
        static let tree: CGFloat = 16
        /// Application bar buttons (Home, Undo, Redo) (18 pt).
        static let bar: CGFloat = 18
        /// Right-hand panel and dialog header icons (20 pt).
        static let panel: CGFloat = 20
        /// Floating viewport tiles (Navigation, Selection), timeline chips, constraints and ring (22 pt).
        static let tile: CGFloat = 22
        /// Primary ribbon command buttons and workspace switcher (24 pt).
        static let ribbon: CGFloat = 24
    }

    // MARK: Layout

    /// Structural chrome dimensions shared across workspaces.
    enum Layout {
        /// Keep the desktop ribbon compact and give iPad commands a full finger target.
        #if os(iOS)
        static let ribbonButton = CGSize(width: 44, height: 44)
        #else
        static let ribbonButton = CGSize(width: 40, height: 36)
        #endif
        /// One width for every right-hand panel and dialog.
        static let panelWidth: CGFloat = 320
        /// Width of the left-hand Browser panel.
        static let browserWidth: CGFloat = 264
        /// Leading clearance on macOS for the window's close, minimise and zoom buttons.
        static let macWindowControlsInset: CGFloat = 72
        /// Top clearance beneath the app bar and ribbon for floating status banners.
        static let toastTopOffset: CGFloat = 165
    }

    static let panelWidth: CGFloat = Layout.panelWidth
    static let browserWidth: CGFloat = Layout.browserWidth

    // MARK: Motion

    /// Shared motion tokens for panels, menus, controls and Reduce Motion.
    enum Motion {
        /// Panels, menus, selection and toggles (0.32 s, 0.86 damping).
        static let spring = Animation.spring(response: 0.32, dampingFraction: 0.86)
        /// Tactile press feedback on ribbon and bar buttons (0.20 s, 0.70 damping).
        static let press = Animation.spring(response: 0.20, dampingFraction: 0.70)
        /// Subtle fades, scroll alignment and marker transitions (0.15 s).
        static let quick = Animation.easeOut(duration: 0.15)
        /// Direct-manipulation drag tracking and keyboard lift (0.22 s).
        static let interactive = Animation.interactiveSpring(response: 0.22, dampingFraction: 0.86)
        /// Cross-fade fallback when Reduce Motion is enabled (0.15 s).
        static let reduced = Animation.easeInOut(duration: 0.15)

        /// Returns `animation`, or `reduced` when Reduce Motion is active.
        static func resolve(_ animation: Animation = spring, reduceMotion: Bool) -> Animation {
            reduceMotion ? reduced : animation
        }

        /// Press feedback scale: subtle tactile squeeze normally, static under Reduce Motion.
        static func pressScale(pressed: Bool, reduceMotion: Bool) -> CGFloat {
            pressed && !reduceMotion ? 0.94 : 1.0
        }

        /// Trailing panel slide+fade, degrading to cross-fade under Reduce Motion.
        static func panelTransition(reduceMotion: Bool) -> AnyTransition {
            reduceMotion ? .opacity : .move(edge: .trailing).combined(with: .opacity)
        }

        /// Top status banner slide+fade, degrading to cross-fade under Reduce Motion.
        static func bannerTransition(reduceMotion: Bool) -> AnyTransition {
            reduceMotion ? .opacity : .move(edge: .top).combined(with: .opacity)
        }

        /// Floating menu / command ring pop-in, degrading to cross-fade under Reduce Motion.
        static func menuTransition(reduceMotion: Bool) -> AnyTransition {
            reduceMotion ? .opacity : .opacity.combined(with: .scale(scale: 0.92))
        }
    }

    /// The one spring panels, chips and pressed controls move with.
    static let spring = Motion.spring
}

/// Animates value changes on Trigon's shared spring (or another `Theme.Motion` curve),
/// automatically degrading to `Theme.Motion.reduced` when Reduce Motion is enabled.
private struct ReduceMotionAnimation<V: Equatable>: ViewModifier {
    let animation: Animation
    let value: V
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    func body(content: Content) -> some View {
        content.animation(Theme.Motion.resolve(animation, reduceMotion: reduceMotion), value: value)
    }
}

/// A section's small capitals in a panel ("JOINTS", "SIMULATE"): one style everywhere.
struct SectionCaption: View {
    let text: String
    init(_ text: String) { self.text = text }
    var body: some View {
        Text(text.uppercased()).font(Theme.font(.caption, weight: .semibold)).tracking(0.6).foregroundStyle(Theme.dim)
    }
}

/// A switch that reads on and off at a glance: on, a light track with a graphite knob; off, a
/// dim track with a light knob.
struct TrigonToggleStyle: ToggleStyle {
    func makeBody(configuration: Configuration) -> some View {
        HStack {
            configuration.label
            Spacer(minLength: Theme.Space.md)
            ZStack(alignment: configuration.isOn ? .trailing : .leading) {
                Capsule().fill(configuration.isOn ? Theme.accent : Theme.selected).frame(width: 46, height: 28)
                Circle().fill(configuration.isOn ? Theme.graphite : Theme.knob).frame(width: 22, height: 22).padding(3)
                    .shadow(color: .black.opacity(0.25), radius: 1.5, y: 1)
            }
            .trigonAnimation(Theme.Motion.spring, value: configuration.isOn)
            .onTapGesture { configuration.isOn.toggle() }
            // Read as a system switch; its own style set, or it would draw with this one again
            // (and again, without end).
            .accessibilityRepresentation { Toggle(isOn: configuration.$isOn) { configuration.label }.toggleStyle(.switch) }
        }
        .contentShape(Rectangle())
    }
}

extension View {
    /// Animates changes to `value` on Trigon's shared motion tokens, honouring Reduce Motion.
    func trigonAnimation<V: Equatable>(_ animation: Animation = Theme.Motion.spring, value: V) -> some View {
        modifier(ReduceMotionAnimation(animation: animation, value: value))
    }

    /// A pane of Liquid Glass (a graphite material before iPadOS and macOS 26).
    @ViewBuilder func glassPane(_ radius: CGFloat = Theme.Radius.pane) -> some View {
        if #available(iOS 26, macOS 26, *) {
            self.glassEffect(.regular.tint(Theme.graphite.opacity(0.72)), in: RoundedRectangle(cornerRadius: radius))
        } else {
            self.background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: radius))
                .background(Theme.graphite.opacity(0.75), in: RoundedRectangle(cornerRadius: radius))
                .overlay(RoundedRectangle(cornerRadius: radius).stroke(Theme.border))
        }
    }
}

// MARK: - End Design System

/// Canonical copy and search-result diagnostics for empty states (empty design, no selection,
/// and no search/analysis results), kept pure so unit tests verify every state tells the user
/// what to do next.
enum EmptyState {
    static let emptyDesignTitle = "Empty design"
    static let emptyDesignDetail = "Start a sketch, add a solid from Create, or hold empty space for the command ring."
    static let emptyHistory = "No features yet — start a sketch or add a solid above."
    static let emptyDrawingTitle = "Nothing to draw yet"
    static let emptyDrawingDetail = "Switch to Design and model a part first; its views, dimensions and title block will appear here."

    static func noSearchResults(query: String, tab: String, otherTabs: [String]) -> String {
        let trimmed = query.trimmingCharacters(in: .whitespacesAndNewlines)
        if otherTabs.isEmpty {
            return "No commands matching “\(trimmed)” — check spelling or clear search."
        }
        return "No matches for “\(trimmed)” in \(tab) — found in \(otherTabs.joined(separator: ", "))."
    }
}

/// What a selection field takes.
enum Accepts: Equatable {
    case faces, edges, profiles, faceOrPlane, bodies
    /// Shown sketches: a tap on any of a sketch's curves picks the sketch.
    case sketches
    /// Curves of one shown sketch, in the order tapped.
    case curves
}

/// One selection field of a command's dialog.
struct PickField: Equatable {
    let key: String
    let label: String
    let accepts: Accepts
    /// One pick: a new one replaces it (and the dialog moves on to the next field).
    var single = false
    /// What the field shows when empty.
    var empty = "Select"
}

/// A command, as data: what its dialog asks for and the engine command OK sends. Porting a
/// SolidCraft command to the native app is one of these and a test of what it sends.
struct CommandSpec {
    var icon: String
    var available = true
    var picks: [PickField] = []
    /// Name, default, unit.
    var values: [(String, Double, String)] = []
    /// Key, label, options (tag, title); the first option is the default.
    var choices: [(String, String, [(String, String)])] = []
    /// Offers New Body / Join / Cut.
    var operation = false
    /// The menus that list the design's joints: a choice with no options of its own.
    var jointMenus: [String] { choices.filter { $0.2.isEmpty }.map(\.0) }
    /// The engine command, or nil while something it needs is missing.
    var build: (CommandInputs) -> (String, [String: Any])? = { _ in nil }
}

/// What a dialog holds, as a spec's `build` reads it.
struct CommandInputs {
    let dialog: CommandDialog
    let bodies: [Int: String]
    let profilePoints: [SIMD2<Double>]
    /// Each body's occurrence (the component instance it is in), for joints.
    var occurrences: [Int: String] = [:]

    func v(_ key: String) -> Double { dialog.values[key] ?? 0 }
    func choice(_ key: String) -> String { dialog.choices[key] ?? dialog.options(for: key).first?.0 ?? "" }
    func picks(_ key: String) -> [Pick] { dialog.fields[key] ?? [] }
    /// The bodies a field's picks are on, by name, each once.
    func names(_ key: String) -> [String] {
        var seen = Set<Int>()
        return picks(key).filter { seen.insert($0.body).inserted }.compactMap { bodies[$0.body] }
    }
    static func point(_ p: Pick) -> [Double] { [p.point.x, p.point.y, p.point.z] }
    func edge(_ p: Pick) -> [String: Any]? { bodies[p.body].map { ["body": $0, "index": p.index] } }
    /// The sketch's chosen profiles by a point inside each (none chosen: all).
    var profiles: [[String: Any]] {
        dialog.profiles.sorted().filter { $0 < profilePoints.count }.map { ["point": [profilePoints[$0].x, profilePoints[$0].y]] }
    }
}

/// A modelling command as SolidCraft runs it: chosen from the ribbon, it opens its dialog on the
/// right; picks in the viewport fill its selection fields; OK runs it in the engine.
enum ModelCommand: String, CaseIterable, Identifiable {
    case sketch = "New Sketch", sketch3d = "3D Sketch", extrude = "Extrude", revolve = "Revolve", hole = "Hole"
    case box = "Box", cylinder = "Cylinder", sphere = "Sphere"
    case fillet = "Fillet", chamfer = "Chamfer", shell = "Shell", pressPull = "Press Pull"
    case combine = "Combine", emboss = "Emboss", rib = "Rib", web = "Web", coil = "Coil"
    case draft = "Draft", offsetFace = "Offset Face", splitBody = "Split Body", thread = "Thread", scale = "Scale"
    case torus = "Torus", planeAngle = "Plane at Angle", midplane = "Midplane"
    case move = "Move / Copy", mirror = "Mirror", pattern = "Pattern"
    case parameters = "Parameters", offsetPlane = "Offset Plane"
    case planeTwoEdges = "Plane Through Two Edges", planeTangent = "Tangent Plane"
    case axisCylinder = "Axis Through Cylinder", axisEdge = "Axis on Edge", axisTwoPlanes = "Axis Through Two Planes"
    case pointCenter = "Point at Centre", pointTwoEdges = "Point at Two Edges"
    case sweep = "Sweep", loft = "Loft"
    case surfaceExtrude = "Surface Extrude", surfaceRevolve = "Surface Revolve", surfaceLoft = "Surface Loft"
    case surfaceSweep = "Surface Sweep", patch = "Patch", thicken = "Thicken", stitch = "Stitch"
    case offsetSurface = "Offset Surface"
    case surfaceTrim = "Trim", untrim = "Untrim", surfaceExtend = "Extend", blendSurface = "Blend Surface"
    case ruledSurface = "Ruled Surface", reverseNormal = "Reverse Normal", unstitch = "Unstitch"
    case baseFlange = "Base Flange", edgeFlange = "Edge Flange", pathFlange = "Path Flange", hem = "Hem", fold = "Fold"
    case jog = "Jog", bead = "Bead", perforate = "Perforate", sheetTab = "Tab"
    case unfold = "Unfold", refold = "Refold", convertSheet = "Convert to Sheet Metal", sheetRules = "Sheet Metal Rule"
    case componentsFromBodies = "Components from Bodies", joint = "Joint", driveJoint = "Drive Joint"
    case asBuiltJoint = "As-Built Joint", jointLimits = "Joint Limits", rigidGroup = "Rigid Group"
    case gear = "Gear", rackPinion = "Rack and Pinion", screw = "Screw", cam = "Cam", motionLink = "Motion Link"
    case contactSet = "Contact Set", explode = "Exploded View"
    case boss = "Boss", snapFit = "Snap Fit", lip = "Lip", rest = "Rest", plasticRule = "Plastic Rule"
    case convertMesh = "Convert Mesh"

    /// The Plastic tab.
    static let plasticTools: [ModelCommand] = [.boss, .snapFit, .lip, .rest, .plasticRule]

    /// The Solid tab's Assemble group.
    static let assembleTools: [ModelCommand] = [.componentsFromBodies, .joint, .asBuiltJoint, .driveJoint, .jointLimits, .rigidGroup,
                                                .gear, .rackPinion, .screw, .cam, .motionLink, .contactSet, .explode]

    /// The Sheet Metal tab's groups.
    static let sheetCreate: [ModelCommand] = [.baseFlange, .edgeFlange, .pathFlange, .sheetTab, .hem, .fold]
    static let sheetModify: [ModelCommand] = [.jog, .bead, .perforate, .unfold, .refold, .convertSheet, .sheetRules]

    /// The Surface tab, in its order.
    static let surfaceTools: [ModelCommand] = [.surfaceExtrude, .surfaceRevolve, .surfaceSweep, .surfaceLoft, .patch, .offsetSurface, .thicken, .stitch]
    /// The Surface tab's Modify group.
    static let surfaceEdits: [ModelCommand] = [.surfaceTrim, .untrim, .surfaceExtend, .blendSurface, .ruledSurface, .reverseNormal, .unstitch]

    var id: String { rawValue }

    // Shared building blocks.
    private static let world = [("X", "X"), ("Y", "Y"), ("Z", "Z")]
    private static let planes = [("XY", "XY"), ("XZ", "XZ"), ("YZ", "YZ")]
    private static let directions = ["+Z", "-Z", "+X", "-X", "+Y", "-Y"].map { ($0, $0) }
    /// A unit vector along a world axis named like "+Z" or "-X".
    static func axis(_ name: String) -> [Double] {
        let s: Double = name.hasPrefix("-") ? -1 : 1
        switch name.last {
        case "X": return [s, 0, 0]
        case "Y": return [0, s, 0]
        default: return [0, 0, s]
        }
    }
    private static let jointTypes = [("rigid", "Rigid"), ("revolute", "Revolute"), ("slider", "Slider"), ("cylindrical", "Cylindrical"),
                                     ("ball", "Ball"), ("planar", "Planar")]
    /// A driving and a driven joint, from the design's joints.
    private static let twoJoints: [(String, String, [(String, String)])] = [("a", "Driving joint", []), ("b", "Driven joint", [])]
    /// The picked edges of one body (the first pick's), as points on them, with that body.
    private static func edgesOfOne(_ i: CommandInputs, _ key: String) -> (String, [[Double]])? {
        let picks = i.picks(key)
        guard let first = picks.first, let body = i.bodies[first.body] else { return nil }
        return (body, picks.filter { $0.body == first.body }.map(CommandInputs.point))
    }

    /// Two different joints as `a` and `b`, or nil.
    private static func jointPair(_ i: CommandInputs) -> [String: Any]? {
        let (a, b) = (i.choice("a"), i.choice("b"))
        return a.isEmpty || a == b ? nil : ["a": a, "b": b]
    }
    private static func bodies(_ label: String = "Bodies") -> PickField { PickField(key: "bodies", label: label, accepts: .bodies) }
    private static func extrudeLike(_ engine: String, _ i: CommandInputs, _ extra: [String: Any]) -> (String, [String: Any])? {
        guard let sketch = i.dialog.sketch else { return nil }
        var p: [String: Any] = ["sketch": sketch, "operation": i.dialog.operation]
        p.merge(extra) { $1 }
        if !i.profiles.isEmpty { p["profiles"] = i.profiles }
        return (engine, p)
    }

    /// Everything about the command: its dialog and what it sends.
    var spec: CommandSpec {
        switch self {
        case .loft, .surfaceLoft:
            // Sections are whole sketches, from the first to the last.
            let solid = self == .loft
            return CommandSpec(icon: "tg_loft", picks: [PickField(key: "sections", label: "Sections", accepts: .sketches, empty: "Tap each sketch, in order"),
                                                        PickField(key: "rails", label: "Rail", accepts: .curves, empty: "Optional: a guide curve"),
                                                        PickField(key: "centerline", label: "Centre line", accepts: .curves, empty: "Optional: a spine")],
                               operation: solid) { i in
                let sections = i.picks("sections").compactMap(\.sketch)
                guard sections.count >= 2 else { return nil }
                var p: [String: Any] = ["sections": sections.map { ["sketch": $0] }]
                // A centre line, else a guide rail (the engine takes one or the other).
                let spine = i.picks("centerline"), rail = i.picks("rails")
                if let sketch = spine.first?.sketch {
                    p["centerline"] = ["sketch": sketch, "curves": spine.compactMap(\.curve)]
                } else if let sketch = rail.first?.sketch {
                    p["rails"] = [["sketch": sketch, "curves": rail.compactMap(\.curve)]]
                }
                if solid { p["operation"] = i.dialog.operation }
                return (solid ? "solid.loft" : "surface.loft", p)
            }
        case .sweep, .surfaceSweep:
            let solid = self == .sweep
            return CommandSpec(icon: "tg_sweep", picks: [PickField(key: "profile", label: "Profile", accepts: .sketches, single: true, empty: "Tap a sketch"),
                                                         PickField(key: "path", label: "Path", accepts: .curves, empty: "Tap its curves, in order"),
                                                         PickField(key: "rail", label: "Rail", accepts: .curves, empty: "Optional: a guide curve")],
                               values: [("Twist", 0, "deg"), ("Scale", 1, "×")], operation: solid) { i in
                let path = i.picks("path")
                guard let profile = i.picks("profile").first?.sketch, let pathSketch = path.first?.sketch else { return nil }
                var p: [String: Any] = ["sketch": profile, "path_sketch": pathSketch, "path": path.compactMap(\.curve)]
                if solid { p["operation"] = i.dialog.operation }
                let rail = i.picks("rail")
                if let railSketch = rail.first?.sketch {
                    // A guide rail rules how the profile turns and grows along the path.
                    p["rails"] = [["sketch": railSketch, "curves": rail.compactMap(\.curve)]]
                } else {
                    if i.v("Twist") != 0 { p["twist"] = "\(i.v("Twist")) deg" }
                    if i.v("Scale") != 1, i.v("Scale") > 0 { p["scale"] = i.v("Scale") }
                }
                return (solid ? "solid.sweep" : "surface.sweep", p)
            }
        case .surfaceExtrude, .patch:
            // Walls up from a sketch's profiles, or the profiles themselves as faces.
            let extrude = self == .surfaceExtrude
            return CommandSpec(icon: extrude ? "tg_extrude" : "tg_patch", picks: [PickField(key: "profiles", label: "Profiles", accepts: .profiles)],
                               values: extrude ? [("Distance", 10, "mm")] : []) { i in
                guard let sketch = i.dialog.sketch else { return nil }
                var p: [String: Any] = ["sketch": sketch]
                if extrude { p["distance"] = i.v("Distance") }
                if !i.profiles.isEmpty { p["profiles"] = i.profiles }
                return (extrude ? "surface.extrude" : "surface.patch", p)
            }
        case .surfaceRevolve:
            return CommandSpec(icon: "tg_revolve", picks: [PickField(key: "profiles", label: "Profiles", accepts: .profiles)],
                               values: [("Angle", 360, "deg")], choices: [("axis", "Axis", [("x", "Sketch X"), ("y", "Sketch Y")] + Self.world)]) { i in
                guard let sketch = i.dialog.sketch else { return nil }
                var p: [String: Any] = ["sketch": sketch, "axis": i.choice("axis"), "angle": "\(i.v("Angle")) deg"]
                if !i.profiles.isEmpty { p["profiles"] = i.profiles }
                return ("surface.revolve", p)
            }
        case .thicken:
            return CommandSpec(icon: "tg_thicken", picks: [Self.bodies("Surfaces")], values: [("Thickness", 1, "mm")], operation: true) { i in
                let names = i.names("bodies")
                guard !names.isEmpty else { return nil }
                return ("surface.thicken", ["bodies": names, "thickness": i.v("Thickness"), "operation": i.dialog.operation])
            }
        case .stitch:
            return CommandSpec(icon: "tg_stitch", picks: [Self.bodies("Surfaces")]) { i in
                let names = i.names("bodies")
                guard names.count >= 2 else { return nil }
                return ("surface.stitch", ["bodies": names])
            }
        case .componentsFromBodies:
            return CommandSpec(icon: "tg_component", picks: [Self.bodies()]) { i in
                let names = i.names("bodies")
                return names.isEmpty ? nil : ("component.from_bodies", ["bodies": names])
            }
        case .joint:
            // A face of each part: b moves to meet a, then turns or slides as the type lets it.
            return CommandSpec(icon: "tg_joint", picks: [PickField(key: "a", label: "Part A face", accepts: .faces, single: true),
                                                         PickField(key: "b", label: "Part B face", accepts: .faces, single: true)],
                               values: [("Angle", 0, "deg"), ("Offset", 0, "mm")], choices: [("type", "Type", Self.jointTypes)]) { i in
                guard let a = i.picks("a").first, let b = i.picks("b").first, a.body != b.body,
                      let oa = i.occurrences[a.body], let ob = i.occurrences[b.body] else { return nil }
                var p: [String: Any] = ["type": i.choice("type"), "a": ["occurrence": oa, "face": CommandInputs.point(a)],
                                        "b": ["occurrence": ob, "face": CommandInputs.point(b)]]
                if i.v("Angle") != 0 { p["angle"] = i.v("Angle") }
                if i.v("Offset") != 0 { p["offset"] = i.v("Offset") }
                return ("joint.create", p)
            }
        case .driveJoint:
            // The joint from the design's (its menu's options come from it), to an angle or distance.
            return CommandSpec(icon: "tg_drive", values: [("Value", 45, "deg or mm")], choices: [("joint", "Joint", [])]) { i in
                let joint = i.choice("joint")
                return joint.isEmpty ? nil : ("joint.drive", ["joint": joint, "value": i.v("Value")])
            }
        case .explode:
            // Parts pushed apart from the assembly's middle (the design keeps the view), or put
            // back together.
            return CommandSpec(icon: "tg_explode", values: [("Scale", 1, "×")],
                               choices: [("show", "Show", [("exploded", "Exploded"), ("assembled", "Assembled")])]) { i in
                i.choice("show") == "assembled" ? ("explode.show", ["view": "none"]) : ("trigon.explode", ["scale": i.v("Scale")])
            }
        case .jointLimits:
            // Both zero clears the joint's limits.
            return CommandSpec(icon: "tg_joint", values: [("Min", -90, "deg or mm"), ("Max", 90, "deg or mm")],
                               choices: [("joint", "Joint", [])]) { i in
                let joint = i.choice("joint")
                guard !joint.isEmpty else { return nil }
                if i.v("Min") == 0, i.v("Max") == 0 { return ("joint.limits", ["joint": joint]) }
                return ("joint.limits", ["joint": joint, "min": i.v("Min"), "max": i.v("Max")])
            }
        case .asBuiltJoint:
            // Two parts where they stand: the joint keeps them so.
            return CommandSpec(icon: "tg_as_built", picks: [PickField(key: "a", label: "Part A", accepts: .bodies, single: true),
                                                            PickField(key: "b", label: "Part B", accepts: .bodies, single: true)],
                               choices: [("type", "Type", Self.jointTypes)]) { i in
                guard let a = i.picks("a").first, let b = i.picks("b").first, a.body != b.body,
                      let oa = i.occurrences[a.body], let ob = i.occurrences[b.body] else { return nil }
                return ("joint.as_built", ["type": i.choice("type"), "a": oa, "b": ob])
            }
        case .rigidGroup:
            return CommandSpec(icon: "tg_rigid_group", picks: [Self.bodies("Parts")]) { i in
                var seen = Set<String>()
                let parts = i.picks("bodies").compactMap { i.occurrences[$0.body] }.filter { seen.insert($0).inserted }
                return parts.count < 2 ? nil : ("joint.rigid_group", ["occurrences": parts])
            }
        case .contactSet:
            // Parts that touch but do not pass through each other while joints are driven.
            return CommandSpec(icon: "tg_contact", picks: [Self.bodies("Parts")]) { i in
                var seen = Set<String>()
                let parts = i.picks("bodies").compactMap { i.occurrences[$0.body] }.filter { seen.insert($0).inserted }
                return parts.count < 2 ? nil : ("contact.create", ["occurrences": parts])
            }
        case .gear:
            return CommandSpec(icon: "tg_gear", values: [("Teeth A", 20, ""), ("Teeth B", 40, "")],
                               choices: Self.twoJoints + [("mesh", "Mesh", [("external", "External"), ("internal", "Internal (ring)")])]) { i in
                guard var p = Self.jointPair(i) else { return nil }
                p["ra"] = i.v("Teeth A"); p["rb"] = i.v("Teeth B")
                if i.choice("mesh") == "internal" { p["internal"] = true }
                return ("joint.gear", p)
            }
        case .rackPinion:
            return CommandSpec(icon: "tg_rack_pinion", values: [("Radius", 10, "mm")], choices: Self.twoJoints) { i in
                guard var p = Self.jointPair(i) else { return nil }
                p["radius"] = i.v("Radius")
                return ("joint.rack_pinion", p)
            }
        case .screw:
            // One cylindrical joint (its turn drives its travel), or a turning and a sliding one.
            return CommandSpec(icon: "tg_screw", values: [("Pitch", 1, "mm")], choices: Self.twoJoints) { i in
                let (a, b) = (i.choice("a"), i.choice("b"))
                guard !a.isEmpty else { return nil }
                var p: [String: Any] = a == b ? ["joint": a] : ["a": a, "b": b]
                p["pitch"] = i.v("Pitch")
                return ("joint.screw", p)
            }
        case .cam:
            // A follower riding a cam: the cam's revolute joint turns, its outline (tapped edges)
            // sets where the follower's slider or revolute joint goes.
            return CommandSpec(icon: "tg_cam", picks: [PickField(key: "outline", label: "Cam outline", accepts: .edges, empty: "Tap the cam's edges")],
                               values: [("Roller radius", 5, "mm")],
                               choices: [("a", "Cam joint", []), ("b", "Follower joint", []),
                                         ("follower", "Follower", [("knife", "Knife"), ("roller", "Roller"), ("flat", "Flat")]),
                                         ("side", "Rides", [("this", "This side"), ("other", "Other side")])]) { i in
                guard var p = Self.jointPair(i), let (_, edges) = Self.edgesOfOne(i, "outline"),
                      let first = i.picks("outline").first else { return nil }
                var profile: [String: Any] = ["edges": edges]
                if let o = i.occurrences[first.body] { profile["occurrence"] = o }
                p["profile"] = profile
                p["follower"] = i.choice("follower")
                if i.choice("follower") == "roller" {
                    guard i.v("Roller radius") > 0 else { return nil }
                    p["radius"] = i.v("Roller radius")
                }
                if i.choice("side") == "other" { p["flip"] = true }
                return ("joint.cam", p)
            }
        case .motionLink:
            return CommandSpec(icon: "tg_motion_link", values: [("Ratio", 1, ""), ("Offset", 0, "deg or mm")], choices: Self.twoJoints) { i in
                guard var p = Self.jointPair(i) else { return nil }
                p["ratio"] = i.v("Ratio"); p["offset"] = i.v("Offset")
                return ("joint.motion_link", p)
            }
        case .convertMesh:
            return CommandSpec(icon: "tg_body", picks: [PickField(key: "body", label: "Mesh body", accepts: .bodies, single: true)],
                               values: [("Tolerance", 0.05, "mm")]) { i in
                guard let body = i.names("body").first else { return nil }
                return ("trigon.convert_mesh", ["body": body, "tolerance": "\(i.v("Tolerance")) mm"])
            }
        case .plasticRule:
            // Trigon's plastic rule, made active: the wall and draft plastic features take.
            return CommandSpec(icon: "tg_plastic_rule", values: [("Thickness", 2, "mm"), ("Draft", 1, "deg")]) { i in
                guard i.v("Thickness") > 0 else { return nil }
                return ("plastic.manage_rules", ["name": "Trigon", "thickness": "\(i.v("Thickness")) mm", "draft": "\(i.v("Draft")) deg", "active": true])
            }
        case .boss, .rest, .snapFit, .lip:
            // A feature at a tapped face; its sizes in the dialog.
            let face = PickField(key: "face", label: self == .lip ? "Rim face" : "Face", accepts: .faces, single: true)
            let spec: (icon: String, values: [(String, Double, String)], choices: [(String, String, [(String, String)])])
            switch self {
            case .boss: spec = ("tg_boss", [("Diameter", 8, "mm"), ("Height", 10, "mm"), ("Hole", 3, "mm")], [])
            case .rest: spec = ("tg_rest", [("Width", 10, "mm"), ("Height", 2, "mm")], [])
            case .snapFit: spec = ("tg_snap_fit", [("Length", 8, "mm"), ("Thickness", 1.5, "mm"), ("Width", 5, "mm"),
                                                   ("Catch Depth", 1, "mm"), ("Catch Length", 2, "mm")], [("hook", "Hook", Self.directions)])
            default: spec = ("tg_lip", [("Width", 1, "mm"), ("Height", 1.5, "mm")], [("type", "Type", [("lip", "Lip"), ("groove", "Groove")])])
            }
            let kind = self
            return CommandSpec(icon: spec.icon, picks: [face], values: spec.values, choices: spec.choices) { i in
                guard let f = i.picks("face").first else { return nil }
                let at = CommandInputs.point(f)
                switch kind {
                case .boss:
                    return ("plastic.boss", ["position": at, "diameter": i.v("Diameter"), "height": i.v("Height"), "hole_diameter": i.v("Hole")])
                case .rest:
                    return ("plastic.rest", ["position": at, "width": i.v("Width"), "height": i.v("Height")])
                case .snapFit:
                    return ("plastic.snap_fit", ["position": at, "hook": Self.axis(i.choice("hook")), "length": i.v("Length"),
                                                 "thickness": i.v("Thickness"), "width": i.v("Width"),
                                                 "catch_depth": i.v("Catch Depth"), "catch_length": i.v("Catch Length")])
                default:
                    return ("plastic.lip", ["face": at, "width": i.v("Width"), "height": i.v("Height"), "type": i.choice("type")])
                }
            }
        case .sheetRules:
            // Trigon's own rule, made active: the thickness and bend radius every sheet takes.
            return CommandSpec(icon: "tg_sheet_rules", values: [("Thickness", 2.5, "mm"), ("Bend Radius", 2.5, "mm")]) { i in
                guard i.v("Thickness") > 0 else { return nil }
                return ("sheet.manage_rules", ["name": "Trigon", "thickness": "\(i.v("Thickness")) mm",
                                               "bend_radius": "\(i.v("Bend Radius")) mm", "active": true])
            }
        case .baseFlange:
            return CommandSpec(icon: "tg_flange", picks: [PickField(key: "profiles", label: "Profiles", accepts: .profiles)]) { i in
                guard let sketch = i.dialog.sketch else { return nil }
                var base: [String: Any] = ["sketch": sketch]
                if !i.profiles.isEmpty { base["profiles"] = i.profiles }
                return ("sheet.flange", ["base": base])
            }
        case .edgeFlange, .hem:
            let flange = self == .edgeFlange
            return CommandSpec(icon: flange ? "tg_flange" : "tg_hem", picks: [PickField(key: "edges", label: "Edges", accepts: .edges)],
                               values: flange ? [("Height", 15, "mm"), ("Angle", 90, "deg")] : [("Length", 6, "mm")]) { i in
                let edges = i.picks("edges").map(CommandInputs.point)
                guard !edges.isEmpty else { return nil }
                return flange ? ("sheet.flange", ["edges": edges, "height": i.v("Height"), "angle": "\(i.v("Angle")) deg"])
                              : ("sheet.hem", ["edges": edges, "length": i.v("Length")])
            }
        case .sheetTab:
            // A tab: a sketch's profiles, drawn on a sheet's face or level with it, join that
            // panel through the sheet's thickness (and unfold with it).
            return CommandSpec(icon: "tg_sheet_tab", picks: [PickField(key: "profiles", label: "Profiles", accepts: .profiles)]) { i in
                guard let sketch = i.dialog.sketch else { return nil }
                var p: [String: Any] = ["sketch": sketch]
                if !i.profiles.isEmpty { p["profiles"] = i.profiles }
                return ("sheet.tab", p)
            }
        case .jog:
            // A step in the sheet: two bends and a wall along a line drawn across a flat panel,
            // the offset measured outside to outside.
            return CommandSpec(icon: "tg_jog", picks: [PickField(key: "line", label: "Line", accepts: .curves, single: true, empty: "Tap a line across the sheet")],
                               values: [("Offset", 10, "mm"), ("Angle", 90, "deg")]) { i in
                guard let line = i.picks("line").first, let sketch = line.sketch, let curve = line.curve else { return nil }
                return ("sheet.jog", ["sketch": sketch, "curve": curve, "offset": i.v("Offset"), "angle": "\(i.v("Angle")) deg"])
            }
        case .bead:
            // Stiffening ribs pressed along lines drawn on a flat panel.
            return CommandSpec(icon: "tg_bead", picks: [PickField(key: "lines", label: "Lines", accepts: .curves, empty: "Tap lines on the sheet")],
                               values: [("Depth", 2, "mm"), ("Width", 10, "mm")]) { i in
                let lines = i.picks("lines")
                guard let sketch = lines.first?.sketch else { return nil }
                return ("sheet.bead", ["sketch": sketch, "curves": lines.compactMap(\.curve), "depth": i.v("Depth"), "width": i.v("Width")])
            }
        case .perforate:
            // A field of holes over the whole flat sheet: drawn on the flat pattern, or cut too.
            return CommandSpec(icon: "tg_perforate", picks: [Self.bodies("Sheet (optional)")],
                               values: [("Diameter", 3, "mm"), ("Pitch", 8, "mm")],
                               choices: [("pattern", "Pattern", [("staggered", "Staggered"), ("square", "Square")]),
                                         ("cut", "Holes", [("annotate", "Drawn"), ("model", "Cut")])]) { i in
                var p: [String: Any] = ["diameter": i.v("Diameter"), "pitch": i.v("Pitch"), "pattern": i.choice("pattern"), "cut": i.choice("cut")]
                if let body = i.names("bodies").first { p["body"] = body }
                return ("sheet.perforate", p)
            }
        case .pathFlange:
            // A contour flange: from a sheet edge, a chain of a sketch's lines drawn across it,
            // each line a flange and each corner a bend.
            return CommandSpec(icon: "tg_path_flange",
                               picks: [PickField(key: "edge", label: "Edge", accepts: .edges, single: true, empty: "Tap the sheet edge"),
                                       PickField(key: "lines", label: "Lines", accepts: .curves, empty: "Tap the lines across it, in order")]) { i in
                let lines = i.picks("lines")
                guard let edge = i.picks("edge").first, let sketch = lines.first?.sketch else { return nil }
                return ("sheet.path_flange", ["edge": CommandInputs.point(edge), "sketch": sketch, "curves": lines.compactMap(\.curve)])
            }
        case .fold:
            return CommandSpec(icon: "tg_fold", picks: [PickField(key: "line", label: "Bend line", accepts: .curves, single: true, empty: "Tap a sketch line")],
                               values: [("Angle", 90, "deg")]) { i in
                guard let line = i.picks("line").first, let sketch = line.sketch, let curve = line.curve else { return nil }
                return ("sheet.fold", ["sketch": sketch, "curve": curve, "angle": "\(i.v("Angle")) deg"])
            }
        case .unfold, .refold:
            return CommandSpec(icon: self == .unfold ? "tg_unfold" : "tg_refold",
                               picks: [PickField(key: "body", label: "Sheet", accepts: .bodies, single: true, empty: "The last sheet")]) { i in
                var p: [String: Any] = [:]
                if let body = i.names("body").first { p["body"] = body }
                return (self == .unfold ? "sheet.unfold" : "sheet.refold", p)
            }
        case .convertSheet:
            return CommandSpec(icon: "tg_convert_sheet", picks: [PickField(key: "face", label: "Flat face", accepts: .faces, single: true)]) { i in
                guard let f = i.picks("face").first, let body = i.bodies[f.body] else { return nil }
                return ("sheet.convert", ["body": body, "face": CommandInputs.point(f)])
            }
        case .surfaceTrim:
            // The tap on the surface says which side stays; a tapped face cuts, else a plane.
            return CommandSpec(icon: "tg_trim", picks: [PickField(key: "keep", label: "Side to keep", accepts: .faces, single: true),
                                                                PickField(key: "tool", label: "Cutting face", accepts: .faceOrPlane, single: true,
                                                                          empty: "Or the plane below")],
                               choices: [("plane", "Plane", Self.planes)]) { i in
                guard let keep = i.picks("keep").first, let body = i.bodies[keep.body] else { return nil }
                var p: [String: Any] = ["body": body, "keep": CommandInputs.point(keep)]
                if let t = i.picks("tool").first, let tool = i.bodies[t.body] {
                    p["tool"] = ["body": tool, "point": CommandInputs.point(t)]
                } else {
                    p["plane"] = i.choice("plane")
                }
                return ("surface.trim", p)
            }
        case .untrim:
            return CommandSpec(icon: "tg_untrim", picks: [PickField(key: "face", label: "Face", accepts: .faces, single: true)]) { i in
                guard let f = i.picks("face").first, let body = i.bodies[f.body] else { return nil }
                return ("surface.untrim", ["face": ["body": body, "point": CommandInputs.point(f)]])
            }
        case .surfaceExtend:
            return CommandSpec(icon: "tg_extend", picks: [PickField(key: "edges", label: "Edges", accepts: .edges)],
                               values: [("Distance", 5, "mm")],
                               choices: [("mode", "Extension", [("natural", "Natural"), ("tangent", "Tangent"), ("curvature", "Curvature")])]) { i in
                guard let (body, edges) = Self.edgesOfOne(i, "edges") else { return nil }
                return ("surface.extend", ["body": body, "edges": edges, "distance": i.v("Distance"), "mode": i.choice("mode")])
            }
        case .blendSurface:
            let continuity = [("g1", "Tangent"), ("g2", "Curvature"), ("g0", "Position")]
            return CommandSpec(icon: "tg_blend_surface", picks: [PickField(key: "from", label: "From edge", accepts: .edges, single: true),
                                                                 PickField(key: "to", label: "To edge", accepts: .edges, single: true)],
                               choices: [("continuity", "Continuity", continuity)]) { i in
                guard let (a, ea) = Self.edgesOfOne(i, "from"), let (b, eb) = Self.edgesOfOne(i, "to") else { return nil }
                let g = i.choice("continuity")
                return ("surface.blend", ["from": ["body": a, "edges": ea], "to": ["body": b, "edges": eb], "continuity": [g, g]])
            }
        case .ruledSurface:
            return CommandSpec(icon: "tg_ruled", picks: [PickField(key: "edges", label: "Edges", accepts: .edges)],
                               values: [("Distance", 5, "mm")], choices: [("mode", "Direction", [("normal", "Normal"), ("tangent", "Tangent")])]) { i in
                guard let (body, edges) = Self.edgesOfOne(i, "edges") else { return nil }
                return ("surface.ruled", ["body": body, "edges": edges, "distance": i.v("Distance"), "mode": i.choice("mode")])
            }
        case .reverseNormal:
            return CommandSpec(icon: "tg_reverse_normal", picks: [PickField(key: "body", label: "Surface", accepts: .bodies, single: true)]) { i in
                i.names("body").first.map { ("surface.reverse_normal", ["body": $0]) }
            }
        case .unstitch:
            return CommandSpec(icon: "tg_unstitch", picks: [PickField(key: "body", label: "Surface", accepts: .bodies, single: true)]) { i in
                i.names("body").first.map { ("surface.unstitch", ["body": $0]) }
            }
        case .offsetSurface:
            return CommandSpec(icon: "tg_offset_surface", picks: [PickField(key: "faces", label: "Faces", accepts: .faces)],
                               values: [("Distance", 2, "mm")]) { i in
                let faces = i.picks("faces")
                guard !faces.isEmpty else { return nil }
                return ("surface.offset", ["faces": faces.map(CommandInputs.point), "distance": i.v("Distance")])
            }
        case .sketch:
            return CommandSpec(icon: "tg_new", picks: [PickField(key: "plane", label: "Face", accepts: .faceOrPlane, single: true, empty: "Or the plane below")],
                               choices: [("on", "Plane", Self.planes)]) { i in
                // On a face: a flat one is the plane, a curved one its tangent plane where tapped.
                if let f = i.picks("plane").first { return ("trigon.sketch_on_face", ["face": CommandInputs.point(f)]) }
                return ("sketch.create", ["plane": i.choice("on")])
            }
        case .extrude:
            // Fusion's extrude: how far (a distance, up to a face, through everything, to the
            // next body), which way (one side, flipped, both halves, two distances), a taper
            // and a start offset.
            return CommandSpec(icon: "tg_extrude",
                               picks: [PickField(key: "profiles", label: "Profiles", accepts: .profiles),
                                       PickField(key: "to", label: "To face", accepts: .faces, single: true, empty: "For To Object")],
                               values: [("Distance", 10, "mm"), ("Distance 2", 10, "mm"), ("Taper", 0, "deg"), ("Start offset", 0, "mm")],
                               choices: [("extent", "Extent", [("distance", "Distance"), ("to", "To Object"), ("through", "Through All"), ("next", "To Next")]),
                                         ("direction", "Direction", [("positive", "One Side"), ("negative", "Flipped"), ("symmetric", "Symmetric"), ("two", "Two Sides")])],
                               operation: true) { i in
                var p: [String: Any] = [:]
                switch i.choice("extent") {
                case "to":
                    guard let f = i.picks("to").first else { return nil }
                    p["to"] = CommandInputs.point(f)
                case "through": p["through_all"] = true
                case "next": p["to_next"] = true
                default: p["distance"] = i.v("Distance")
                }
                switch i.choice("direction") {
                case "negative", "symmetric": p["direction"] = i.choice("direction")
                case "two": p["distance2"] = i.v("Distance 2")
                default: break
                }
                if i.v("Taper") != 0 { p["taper"] = "\(i.v("Taper")) deg" }
                if i.v("Start offset") != 0 { p["start_offset"] = i.v("Start offset") }
                return Self.extrudeLike("solid.extrude", i, p)
            }
        case .revolve:
            // How far (an angle, or up to a tapped face) and which way (one side, flipped, split
            // either side, or a second angle back).
            return CommandSpec(icon: "tg_revolve",
                               picks: [PickField(key: "profiles", label: "Profiles", accepts: .profiles),
                                       PickField(key: "to", label: "To face", accepts: .faces, single: true, empty: "For To Object")],
                               values: [("Angle", 360, "deg"), ("Angle 2", 30, "deg")],
                               choices: [("axis", "Axis", [("x", "Sketch X"), ("y", "Sketch Y")] + Self.world),
                                         ("extent", "Extent", [("angle", "Angle"), ("to", "To Object")]),
                                         ("direction", "Direction", [("positive", "One Side"), ("negative", "Flipped"), ("symmetric", "Symmetric"), ("two", "Two Sides")])],
                               operation: true) { i in
                var p: [String: Any] = ["axis": i.choice("axis")]
                if i.choice("extent") == "to" {
                    guard let f = i.picks("to").first else { return nil }
                    p["to"] = CommandInputs.point(f)
                } else {
                    let angle = i.choice("direction") == "negative" ? -i.v("Angle") : i.v("Angle")
                    p["angle"] = "\(angle) deg"
                    switch i.choice("direction") {
                    case "symmetric": p["direction"] = "symmetric"
                    case "two": p["angle2"] = "\(i.v("Angle 2")) deg"
                    default: break
                    }
                }
                return Self.extrudeLike("solid.revolve", i, p)
            }
        case .hole:
            return CommandSpec(icon: "tg_hole", picks: [PickField(key: "face", label: "Face", accepts: .faces, single: true)],
                               values: [("Diameter", 5, "mm"), ("Depth", 10, "mm")]) { i in
                guard let f = i.picks("face").first else { return nil }
                return ("solid.hole", ["position": CommandInputs.point(f), "diameter": i.v("Diameter"), "depth": i.v("Depth")])
            }
        case .box:
            return CommandSpec(icon: "tg_box", values: [("Length", 40, "mm"), ("Width", 30, "mm"), ("Height", 20, "mm")], operation: true) { i in
                ("solid.box", ["length": i.v("Length"), "width": i.v("Width"), "height": i.v("Height"), "operation": i.dialog.operation])
            }
        case .cylinder:
            return CommandSpec(icon: "tg_cylinder", values: [("Radius", 15, "mm"), ("Height", 30, "mm")], operation: true) { i in
                ("solid.cylinder", ["radius": i.v("Radius"), "height": i.v("Height"), "operation": i.dialog.operation])
            }
        case .sphere:
            return CommandSpec(icon: "tg_sphere", values: [("Radius", 15, "mm")], operation: true) { i in
                ("solid.sphere", ["radius": i.v("Radius"), "operation": i.dialog.operation])
            }
        case .fillet, .chamfer:
            let fillet = self == .fillet
            // A fillet's shape: a round; varying from Radius (at the end nearest the first edge's
            // tap) to End radius; a smooth (curvature-continuous) section; or one set by its chord.
            return CommandSpec(icon: fillet ? "tg_fillet" : "tg_chamfer", picks: [PickField(key: "edges", label: "Edges", accepts: .edges)],
                               values: fillet ? [("Radius", 2, "mm"), ("End radius", 4, "mm")] : [("Distance", 1, "mm")],
                               choices: fillet ? [("type", "Shape", [("constant", "Round"), ("variable", "Varying"), ("curvature", "Smooth"), ("chord", "Chord")])] : []) { i in
                let picked = i.picks("edges")
                let edges = picked.compactMap(i.edge)
                guard !edges.isEmpty else { return nil }
                guard fillet else { return ("solid.chamfer", ["edges": edges, "distance": i.v("Distance")]) }
                var p: [String: Any] = ["edges": edges, "radius": i.v("Radius")]
                let shape = i.choice("type")
                if shape != "constant" { p["type"] = shape }
                if shape == "variable", let first = picked.first {
                    p["radius2"] = i.v("End radius")
                    p["start"] = CommandInputs.point(first)
                }
                return ("solid.fillet", p)
            }
        case .shell:
            return CommandSpec(icon: "tg_shell", picks: [PickField(key: "faces", label: "Faces to remove", accepts: .faces)],
                               values: [("Thickness", 2, "mm")]) { i in
                let faces = i.picks("faces")
                guard !faces.isEmpty else { return nil }
                return ("solid.shell", ["faces": faces.map(CommandInputs.point), "thickness": i.v("Thickness")])
            }
        case .pressPull:
            return CommandSpec(icon: "tg_presspull", picks: [PickField(key: "face", label: "Face", accepts: .faces, single: true)],
                               values: [("Distance", 5, "mm")]) { i in
                guard let f = i.picks("face").first else { return nil }
                return ("solid.press_pull", ["face": CommandInputs.point(f), "distance": i.v("Distance")])
            }
        case .combine:
            // SolidCraft's Combine: a target body, the tool bodies joined to it, cut from it or
            // intersected with it.
            return CommandSpec(icon: "tg_combine",
                               picks: [PickField(key: "target", label: "Target body", accepts: .bodies, single: true),
                                       PickField(key: "tools", label: "Tool bodies", accepts: .bodies)],
                               choices: [("operation", "Operation", [("join", "Join"), ("cut", "Cut"), ("intersect", "Intersect")]),
                                         ("keep", "Tools", [("no", "Consume"), ("yes", "Keep")])]) { i in
                guard let target = i.names("target").first else { return nil }
                let tools = i.names("tools").filter { $0 != target }
                guard !tools.isEmpty else { return nil }
                return ("solid.combine", ["target": target, "tools": tools, "operation": i.choice("operation"), "keep_tools": i.choice("keep") == "yes"])
            }
        case .emboss:
            // A sketch's profiles raised from (or cut into) a face, wrapped round a cylinder.
            return CommandSpec(icon: "tg_emboss",
                               picks: [PickField(key: "profiles", label: "Profiles", accepts: .profiles),
                                       PickField(key: "face", label: "Face", accepts: .faces, single: true, empty: "Inferred")],
                               values: [("Depth", 1, "mm")],
                               choices: [("mode", "Mode", [("emboss", "Emboss"), ("deboss", "Deboss")])]) { i in
                guard let sketch = i.dialog.sketch else { return nil }
                var p: [String: Any] = ["sketch": sketch, "depth": i.v("Depth"), "mode": i.choice("mode")]
                if let f = i.picks("face").first { p["face"] = CommandInputs.point(f) }
                if !i.profiles.isEmpty { p["profiles"] = i.profiles }
                return ("solid.emboss", p)
            }
        case .sketch3d:
            // Started at once (no plane to choose); see ContentView.open.
            return CommandSpec(icon: "tg_sketch3d") { _ in ("sketch.create3d", [:]) }
        case .rib, .web:
            // A wall along sketch curves, grown until it meets the part (or to a depth). A rib
            // is one wall along all the curves; a web, a wall along each.
            let rib = self == .rib
            return CommandSpec(icon: rib ? "tg_rib" : "tg_web",
                               picks: [PickField(key: "curves", label: "Curves", accepts: .curves, empty: "Tap sketch curves")],
                               values: [("Thickness", 2, "mm"), ("Depth", 0, "mm")],
                               choices: [("direction", "Grows", [("normal", "Into the part"), ("in_plane", "In the sketch plane")]),
                                         ("side", "Side", [("one", "One side"), ("other", "Other side"), ("both", "Both sides")])]) { i in
                let curves = i.picks("curves")
                guard let sketch = curves.first?.sketch, i.v("Thickness") > 0 else { return nil }
                var p: [String: Any] = ["sketch": sketch, "curves": curves.compactMap(\.curve), "thickness": i.v("Thickness"),
                                        "direction": i.choice("direction")]
                // 0: up to the part.
                if i.v("Depth") > 0 { p["depth"] = i.v("Depth") }
                switch i.choice("side") {
                case "other": p["flip"] = true
                case "both": p["symmetric"] = true
                default: break
                }
                return (rib ? "solid.rib" : "solid.web", p)
            }
        case .coil:
            // A spring or a thread-like helix about Z, from the origin.
            return CommandSpec(icon: "tg_coil",
                               values: [("Diameter", 40, "mm"), ("Turns", 2, ""), ("Pitch", 8, "mm"), ("Section size", 4, "mm")],
                               choices: [("section", "Section", [("circular", "Round"), ("square", "Square"), ("triangle", "Triangle")])],
                               operation: true) { i in
                let d = i.v("Diameter"), turns = i.v("Turns"), pitch = i.v("Pitch"), size = i.v("Section size")
                // The section must stay clear of the axis.
                guard d > 0, turns > 0, pitch > 0, size > 0, size < d else { return nil }
                return ("solid.coil", ["diameter": d, "revolutions": turns, "pitch": pitch, "section_size": size,
                                       "section": i.choice("section"), "operation": i.dialog.operation])
            }
        case .draft:
            return CommandSpec(icon: "tg_draft", picks: [PickField(key: "faces", label: "Faces", accepts: .faces)],
                               values: [("Angle", 3, "deg")], choices: [("neutral", "Neutral", Self.planes)]) { i in
                let faces = i.picks("faces")
                guard !faces.isEmpty else { return nil }
                return ("solid.draft", ["faces": faces.map(CommandInputs.point), "angle": "\(i.v("Angle")) deg", "neutral": i.choice("neutral")])
            }
        case .offsetFace:
            return CommandSpec(icon: "tg_offset_face", picks: [PickField(key: "faces", label: "Faces", accepts: .faces)],
                               values: [("Distance", 1, "mm")]) { i in
                let faces = i.picks("faces")
                guard !faces.isEmpty else { return nil }
                return ("solid.offset_face", ["faces": faces.map(CommandInputs.point), "distance": i.v("Distance")])
            }
        case .splitBody:
            // Tap the body where to cut: the plane goes through that point, across the axis chosen.
            return CommandSpec(icon: "tg_split_body", picks: [PickField(key: "body", label: "Body, where", accepts: .bodies, single: true)],
                               choices: [("across", "Across", Self.world)]) { i in
                guard let at = i.picks("body").first, let name = i.bodies[at.body] else { return nil }
                let normal: [Double] = switch i.choice("across") { case "Y": [0, 1, 0]; case "Z": [0, 0, 1]; default: [1, 0, 0] }
                return ("solid.split_body", ["body": name, "plane": ["origin": CommandInputs.point(at), "normal": normal]])
            }
        case .thread:
            return CommandSpec(icon: "tg_thread", picks: [PickField(key: "face", label: "Cylinder", accepts: .faces, single: true)],
                               choices: [("kind", "Thread", [("cosmetic", "Cosmetic"), ("modeled", "Modeled")])]) { i in
                guard let f = i.picks("face").first else { return nil }
                return ("solid.thread", ["face": CommandInputs.point(f), "modeled": i.choice("kind") == "modeled"])
            }
        case .scale:
            return CommandSpec(icon: "tg_scale", picks: [Self.bodies()], values: [("Factor", 2, "×")]) { i in
                let names = i.names("bodies")
                guard !names.isEmpty, i.v("Factor") > 0 else { return nil }
                return ("solid.scale", ["bodies": names, "factor": i.v("Factor")])
            }
        case .torus:
            return CommandSpec(icon: "tg_torus", values: [("Major radius", 20, "mm"), ("Minor radius", 4, "mm")], operation: true) { i in
                guard i.v("Minor radius") > 0, i.v("Major radius") > i.v("Minor radius") else { return nil }
                return ("solid.torus", ["major": i.v("Major radius"), "minor": i.v("Minor radius"), "operation": i.dialog.operation])
            }
        case .planeAngle:
            return CommandSpec(icon: "tg_plane_angle", values: [("Angle", 30, "deg")],
                               choices: [("base", "Base", Self.planes), ("axis", "About", Self.world)]) { i in
                ("construct.plane.at_angle", ["base": i.choice("base"), "axis": i.choice("axis"), "angle": "\(i.v("Angle")) deg"])
            }
        case .planeTwoEdges:
            return CommandSpec(icon: "tg_plane_two_edges",
                               picks: [PickField(key: "a", label: "First edge", accepts: .edges, single: true),
                                       PickField(key: "b", label: "Second edge", accepts: .edges, single: true)]) { i in
                guard let a = i.picks("a").first, let b = i.picks("b").first else { return nil }
                return ("construct.plane.two_edges", ["a": ["edge": CommandInputs.point(a)], "b": ["edge": CommandInputs.point(b)]])
            }
        case .planeTangent:
            return CommandSpec(icon: "tg_plane_tangent", picks: [PickField(key: "face", label: "Curved face", accepts: .faces, single: true)]) { i in
                guard let f = i.picks("face").first else { return nil }
                return ("construct.plane.tangent", ["face": ["face": CommandInputs.point(f)], "at": CommandInputs.point(f)])
            }
        case .axisCylinder:
            return CommandSpec(icon: "tg_axis_cylinder", picks: [PickField(key: "face", label: "Round face", accepts: .faces, single: true)]) { i in
                guard let f = i.picks("face").first else { return nil }
                return ("construct.axis.through_cylinder", ["face": ["face": CommandInputs.point(f)]])
            }
        case .axisEdge:
            return CommandSpec(icon: "tg_axis_edge", picks: [PickField(key: "edge", label: "Edge", accepts: .edges, single: true)]) { i in
                guard let e = i.picks("edge").first else { return nil }
                return ("construct.axis.edge", ["edge": ["edge": CommandInputs.point(e)]])
            }
        case .axisTwoPlanes:
            return CommandSpec(icon: "tg_axis_two_planes",
                               picks: [PickField(key: "a", label: "First face", accepts: .faces, single: true),
                                       PickField(key: "b", label: "Second face", accepts: .faces, single: true)]) { i in
                guard let a = i.picks("a").first, let b = i.picks("b").first else { return nil }
                return ("construct.axis.two_planes", ["a": ["face": CommandInputs.point(a)], "b": ["face": CommandInputs.point(b)]])
            }
        case .pointCenter:
            return CommandSpec(icon: "tg_point_center", picks: [PickField(key: "edge", label: "Round edge", accepts: .edges, single: true)]) { i in
                guard let e = i.picks("edge").first else { return nil }
                return ("construct.point.center", ["of": ["edge": CommandInputs.point(e)]])
            }
        case .pointTwoEdges:
            return CommandSpec(icon: "tg_point_two_edges",
                               picks: [PickField(key: "a", label: "First edge", accepts: .edges, single: true),
                                       PickField(key: "b", label: "Second edge", accepts: .edges, single: true)]) { i in
                guard let a = i.picks("a").first, let b = i.picks("b").first else { return nil }
                return ("construct.point.two_edges", ["a": ["edge": CommandInputs.point(a)], "b": ["edge": CommandInputs.point(b)]])
            }
        case .midplane:
            return CommandSpec(icon: "tg_plane_midplane",
                               picks: [PickField(key: "a", label: "First face", accepts: .faces, single: true),
                                       PickField(key: "b", label: "Second face", accepts: .faces, single: true)]) { i in
                guard let a = i.picks("a").first, let b = i.picks("b").first else { return nil }
                return ("construct.plane.midplane", ["a": ["face": CommandInputs.point(a)], "b": ["face": CommandInputs.point(b)]])
            }
        case .mirror:
            return CommandSpec(icon: "tg_mirror", picks: [Self.bodies()], choices: [("plane", "Plane", Self.planes)]) { i in
                let names = i.names("bodies")
                guard !names.isEmpty else { return nil }
                return ("solid.mirror", ["bodies": names, "plane": i.choice("plane")])
            }
        case .pattern:
            // Of: the bodies picked, or a feature of the design (a hole, a boss) by name, the
            // features following Bodies in the menu (from the design, as Drive's joints are).
            return CommandSpec(icon: "tg_pattern", picks: [Self.bodies(), PickField(key: "path", label: "Path", accepts: .curves, empty: "For Path: its curves, in order")],
                               values: [("Count", 4, ""), ("Spacing", 20, "mm"), ("Angle", 360, "deg")],
                               choices: [("of", "Of", [("bodies", "Bodies")]),
                                         ("type", "Type", [("rectangular", "Linear"), ("circular", "Circular"), ("path", "Path")]), ("axis", "Axis", Self.world)]) { i in
                let count = Int(i.v("Count").rounded())
                let of = i.choice("of")
                var what: [String: Any]
                if of == "bodies" {
                    let names = i.names("bodies")
                    guard !names.isEmpty else { return nil }
                    what = ["bodies": names]
                } else {
                    what = ["features": [of]]
                }
                guard count >= 2 else { return nil }
                switch i.choice("type") {
                case "circular":
                    return ("solid.pattern.circular", what.merging(["axis": i.choice("axis"), "count": count, "angle": "\(i.v("Angle")) deg"]) { a, _ in a })
                case "path":
                    let path = i.picks("path")
                    guard let sketch = path.first?.sketch else { return nil }
                    return ("solid.pattern.path", what.merging(["path_sketch": sketch, "path": path.compactMap(\.curve), "count": count,
                                                                 "spacing": i.v("Spacing")]) { a, _ in a })
                default:
                    let dir: [Double] = switch i.choice("axis") { case "Y": [0, 1, 0]; case "Z": [0, 0, 1]; default: [1, 0, 0] }
                    return ("solid.pattern.rectangular", what.merging(["dir1": dir, "count1": count, "spacing1": i.v("Spacing")]) { a, _ in a })
                }
            }
        case .move:
            return CommandSpec(icon: "tg_move", picks: [Self.bodies()],
                               values: [("X", 0, "mm"), ("Y", 0, "mm"), ("Z", 10, "mm"), ("Turn", 0, "deg")],
                               choices: [("mode", "Mode", [("move", "Move"), ("copy", "Copy")])]) { i in
                let names = i.names("bodies")
                guard !names.isEmpty else { return nil }
                var p: [String: Any] = ["bodies": names, "translate": [i.v("X"), i.v("Y"), i.v("Z")], "copy": i.choice("mode") == "copy"]
                if i.v("Turn") != 0 { p["axis"] = [0.0, 0.0, 1.0]; p["angle"] = "\(i.v("Turn")) deg" }
                return ("solid.move", p)
            }
        case .offsetPlane:
            return CommandSpec(icon: "tg_plane", picks: [PickField(key: "face", label: "Face", accepts: .faceOrPlane, single: true, empty: "Base plane")],
                               values: [("Offset", 10, "mm")], choices: [("base", "Base", Self.planes)]) { i in
                let base: Any = i.picks("face").first.map { ["face": CommandInputs.point($0)] } ?? i.choice("base")
                return ("construct.plane.offset", ["base": base, "offset": i.v("Offset")])
            }
        case .parameters:
            // Opens the Parameters table, not a dialog.
            return CommandSpec(icon: "tg_params")
        }
    }

    var icon: String { spec.icon }
    var available: Bool { spec.available }
    var values: [(String, Double, String)] { spec.values }
    var choices: [(String, String, [(String, String)])] { spec.choices }
    var hasOperation: Bool { spec.operation }
}

/// A command's dialog in progress: its picks per field, its values and choices, and the engine
/// command OK runs.
struct CommandDialog: Equatable {
    var command: ModelCommand
    /// Picks per selection field (by its key).
    var fields: [String: [Pick]] = [:]
    /// The field taps go into.
    var active: String?
    var profiles: Set<Int> = []
    var values: [String: Double]
    var choices: [String: String]
    var operation = "new"
    /// The sketch an Extrude or Revolve takes its profiles from.
    var sketch: String?
    /// The design's construction planes, offered wherever the origin planes are.
    var planes: [String] = []
    /// The design's construction axes, offered wherever something turns about an axis.
    var axes: [String] = []
    /// Options a menu takes from the design (Drive's joints), after its own.
    var dynamicOptions: [String: [String]] = [:]

    /// Lengths start at round values in `unit` (the command's own in mm).
    init(_ command: ModelCommand, sketch: String? = nil, unit: LengthUnit = .shown) {
        self.command = command
        self.sketch = sketch
        let spec = command.spec
        values = Dictionary(uniqueKeysWithValues: spec.values.map { ($0.0, $0.2 == "mm" ? unit.round($0.1) : $0.1) })
        choices = Dictionary(uniqueKeysWithValues: spec.choices.compactMap { c in c.2.first.map { (c.0, $0.0) } })
        active = spec.picks.first(where: { $0.accepts != .profiles })?.key
    }

    /// A choice's options: a menu of the origin planes also offers the construction planes, and
    /// a turning axis menu the construction axes.
    func options(for key: String) -> [(String, String)] {
        guard let options = command.choices.first(where: { $0.0 == key })?.2 else { return [] }
        let extra = (dynamicOptions[key] ?? []).map { ($0, $0) }
        let ids = options.map(\.0)
        if ids == ["XY", "XZ", "YZ"] { return options + planes.map { ($0, $0) } + extra }
        let turns = key == "axis" && ids.suffix(3) == ["X", "Y", "Z"] && (command != .pattern || choices["type"] == "circular")
        return options + (turns ? axes.map { ($0, $0) } : []) + extra
    }

    /// A field's value as shown: a length (a field in mm) in `unit`, anything else as kept.
    func shown(_ key: String, in unit: LengthUnit = .shown) -> Double {
        let v = values[key] ?? 0
        return isLength(key) ? unit.shown(v) : v
    }

    /// Sets a field from what was typed in `unit` (a length is kept in mm).
    mutating func setShown(_ key: String, _ value: Double, in unit: LengthUnit = .shown) {
        values[key] = isLength(key) ? unit.millimetres(value) : value
    }

    /// What a field's unit reads as: mm becomes the units shown.
    static func unitLabel(_ unit: String, in shown: LengthUnit = .shown) -> String { unit == "mm" ? shown.symbol : unit }

    private func isLength(_ key: String) -> Bool { command.values.first { $0.0 == key }?.2 == "mm" }

    /// Every pick of every field (what the viewport highlights).
    var picks: [Pick] { command.spec.picks.flatMap { fields[$0.key] ?? [] } }

    private var activeField: PickField? { command.spec.picks.first { $0.key == active } }

    /// Whether a tap goes into the active field.
    func takes(_ pick: Pick) -> Bool {
        switch activeField?.accepts {
        case .faces, .faceOrPlane: pick.kind == .face
        case .edges: pick.kind == .edge
        case .bodies: pick.kind == .body || pick.kind == .face || pick.kind == .edge
        case .sketches: pick.kind == .curve
        case .curves: pick.kind == .curve && (fields[activeField?.key ?? ""]?.first.map { $0.sketch == pick.sketch } ?? true)
        default: false
        }
    }

    /// A tap on something the active field takes adds it, or takes it out when it is in
    /// already (a body: any face or edge of it); a single field takes the new one instead and
    /// hands on to the next field.
    mutating func toggle(_ pick: Pick) {
        guard takes(pick), let field = activeField else { return }
        // A sketch is picked whole, whichever of its curves was tapped.
        var pick = pick
        if field.accepts == .sketches { pick.curve = nil }
        // A body field holds the whole body, whichever face or edge was tapped: it lights whole.
        if field.accepts == .bodies { pick = pick.wholeBody }
        var list = fields[field.key] ?? []
        let same: (Pick) -> Bool = switch field.accepts {
        case .bodies: { $0.body == pick.body }
        case .sketches: { $0.sketch == pick.sketch }
        case .curves: { $0.sketch == pick.sketch && $0.curve == pick.curve }
        default: { $0.kind == pick.kind && $0.body == pick.body && $0.index == pick.index }
        }
        if let i = list.firstIndex(where: same) {
            list.remove(at: i)
        } else if field.single {
            list = [pick]
        } else {
            list.append(pick)
        }
        fields[field.key] = list
        let specPicks = command.spec.picks
        if field.single, !list.isEmpty, let at = specPicks.firstIndex(where: { $0.key == field.key }), at + 1 < specPicks.count {
            active = specPicks[at + 1].key
        }
    }

    /// The engine command OK runs, or nil while something it needs is missing.
    func engineCommand(bodies: [Int: String], profilePoints: [SIMD2<Double>], occurrences: [Int: String] = [:]) -> (String, [String: Any])? {
        command.spec.build(CommandInputs(dialog: self, bodies: bodies, profilePoints: profilePoints, occurrences: occurrences))
    }
}

/// What a feature's menu (in the Browser and the History bar) does to it, as engine commands.
enum FeatureAction: String, CaseIterable, Identifiable {
    private static let dragPrefix = "trigon-feature:"

    /// What a history chip carries when dragged.
    static func dragPayload(_ name: String) -> String { dragPrefix + name }

    /// A chip dropped on the feature at `index`: the dragged feature (from `from`) moved there;
    /// nil for anything not dragged from the history, a drop back on itself, or past the end.
    static func reorder(dropped: String, onto index: Int, from: Int, count: Int) -> (String, [String: Any])? {
        guard dropped.hasPrefix(dragPrefix), index != from, (0..<count).contains(index) else { return nil }
        let name = String(dropped.dropFirst(dragPrefix.count))
        guard !name.isEmpty else { return nil }
        return ("timeline.reorder", ["feature": name, "position": index])
    }

    case suppress = "Suppress", moveEarlier = "Move Earlier", moveLater = "Move Later", rollHere = "Roll History to Here", delete = "Delete"
    var id: String { rawValue }

    func title(suppressed: Bool) -> String { self == .suppress && suppressed ? "Unsuppress" : rawValue }

    func icon(suppressed: Bool) -> String {
        switch self {
        case .suppress: suppressed ? "eye" : "eye.slash"
        case .moveEarlier: "arrow.left"
        case .moveLater: "arrow.right"
        case .rollHere: "backward.end.alt"
        case .delete: "trash"
        }
    }

    /// The command for feature `name`, at `index` of the history's `count`; nil when it cannot
    /// (the first feature moves no earlier, the last no later).
    func command(name: String, suppressed: Bool, index: Int, count: Int) -> (String, [String: Any])? {
        switch self {
        case .suppress: ("timeline.suppress", ["feature": name, "suppressed": !suppressed])
        case .moveEarlier: index > 0 ? ("timeline.reorder", ["feature": name, "position": index - 1]) : nil
        case .moveLater: index + 1 < count ? ("timeline.reorder", ["feature": name, "position": index + 1]) : nil
        case .rollHere: ("timeline.roll_to", ["feature": name])
        case .delete: ("timeline.delete", ["feature": name])
        }
    }

    /// Renames feature `name` (what refers to it follows); nil for a blank or the same name.
    static func rename(_ name: String, to new: String) -> (String, [String: Any])? {
        let n = new.trimmingCharacters(in: .whitespaces)
        guard !n.isEmpty, n != name else { return nil }
        return ("timeline.rename", ["feature": name, "name": n])
    }

    /// What deleting a feature takes with it and what fails without it, from
    /// `timeline.dependents`'s answer.
    static func affected(_ json: [String: Any]) -> [String] {
        (json["deleted_with_it"] as? [String] ?? []) + (json["would_fail"] as? [String] ?? [])
    }
}

/// Files in and out of a design: the engine's CAD, mesh and drawing imports, by the file's
/// kind, and its exports.
enum Interchange {
    static let designExtensions = ["trigon", "solidcraft", "sc"]
    /// Solid CAD: STEP, IGES, FreeCAD and Rhino.
    static let cadExtensions = ["step", "stp", "iges", "igs", "fcstd", "3dm"]
    /// Meshes: 3MF, STL, OBJ and glTF.
    static let meshExtensions = ["3mf", "stl", "obj", "glb", "gltf"]
    /// Drawings: DXF and SVG, as sketch curves.
    static let sketchExtensions = ["dxf", "svg"]
    /// Everything Insert takes.
    static var allExtensions: [String] { designExtensions + cadExtensions + meshExtensions + sketchExtensions }
    /// What Export offers: (extension, title).
    static let exports = [("step", "STEP"), ("stl", "STL"), ("3mf", "3MF"), ("obj", "OBJ")]

    /// The command that inserts the file at `url`, or nil for a kind the engine does not take.
    static func insert(_ url: URL) -> (String, [String: Any])? {
        let ext = url.pathExtension.lowercased()
        if designExtensions.contains(ext) { return AssemblyPlacement().command(url, units: .mm) }
        let command = cadExtensions.contains(ext) ? "file.insert_step" : meshExtensions.contains(ext) ? "file.insert_mesh"
            : sketchExtensions.contains(ext) ? "sketch.insert_\(ext)" : nil
        return command.map { ($0, ["path": url.path]) }
    }

    /// Pictures a decal takes.
    static let pictureExtensions = ["png", "jpg", "jpeg", "svg"]

    /// The command that lays the picture at `url` on the face picked (by its body's name and
    /// index), centred where it was tapped; nil for another kind of file or a pick that is no
    /// face of a named body.
    static func decal(_ url: URL, on face: Pick, bodies: [Int: String]) -> (String, [String: Any])? {
        guard face.kind == .face, pictureExtensions.contains(url.pathExtension.lowercased()), let body = bodies[face.body] else { return nil }
        return ("trigon.decal", ["path": url.path, "face": CommandInputs.point(face), "body": body, "index": face.index])
    }

    /// What to say of the bodies that are not in the `file` the engine wrote, which it only mentions (`said`), and
    /// whether the rest of them is a file to use. Nil when they are all in it. An exact file has no place for a mesh;
    /// in a file of meshes a body is missing when none could be made of it, and that is a fault.
    static func leftOut(_ said: Any?, of file: URL?) -> (message: String, usable: Bool)? {
        guard let names = (said as? [String: Any])?["skipped"] as? [String], !names.isEmpty else { return nil }
        let kind = file?.pathExtension.uppercased() ?? ""
        let what = names.count > 3 ? "\(names.count) bodies" : names.map { "\u{201C}\($0)\u{201D}" }.formatted(.list(type: .and).locale(Locale(identifier: "en")))
        if ["STEP", "STP", "IGES", "IGS"].contains(kind) {
            return ("\(what) \(names.count == 1 ? "is a mesh" : "are meshes"), and a \(kind) file only holds exact shapes. All the others are in it.", true)
        }
        return ("\(what) can\u{2019}t be written as \(kind), as no mesh can be made of \(names.count == 1 ? "one of its faces" : "some of their faces"). "
            + "No file was made. Undo what last changed that shape, or export STEP.", false)
    }

    /// The command that exports the design as `ext`, named `name`, into `folder`.
    static func export(_ ext: String, name: String, in folder: URL) -> (String, [String: Any]) {
        ("file.export", ["path": folder.appendingPathComponent("\(name).\(ext)").path])
    }
}

/// Which commands a dialog previews live (the result shown as the values change, before OK):
/// those that shape the model. Not files, sketches, decals or imports, which act beyond the
/// design or change what the app is doing, nor joints, which move parts as a pose would.
enum CommandPreview {
    static func previews(_ command: String) -> Bool {
        let shaping = ["solid.", "surface.", "sheet.", "plastic.", "construct."]
        return shaping.contains { command.hasPrefix($0) }
    }
}

/// The press-and-hold command ring (a marking menu, as in Fusion): held on empty space, the
/// commands used most, round the finger, one tap away.
enum MarkingMenu {
    static let tile = CGSize(width: 72, height: 58)

    static func quickSlots(count: Int, at: CGPoint, in size: CGSize) -> [CGPoint] {
        slots(count: count, at: at, radius: 112, in: size, margin: tile.width / 2 + 4)
    }

    static func sketchTools(threeD: Bool) -> [SketchTool] {
        threeD ? [.select, .line3d, .spline3d, .line, .rectangle, .circle] :
            [.select, .line, .rectangle, .circle, .slot, .spline, .trim, .fillet]
    }

    /// The ring's commands, clockwise from the top.
    static let commands: [ModelCommand] = [.sketch, .extrude, .fillet, .shell, .move, .combine, .box, .hole]

    /// Where each of `count` commands sits: evenly round `at` (clockwise from straight up) at
    /// `radius`, the ring moved as little as it takes to stay `margin` inside `size`.
    static func slots(count: Int, at: CGPoint, radius: CGFloat, in size: CGSize, margin: CGFloat = 24) -> [CGPoint] {
        guard count > 0 else { return [] }
        let reach = radius + margin
        let cx = size.width > 2 * reach ? min(max(at.x, reach), size.width - reach) : size.width / 2
        let cy = size.height > 2 * reach ? min(max(at.y, reach), size.height - reach) : size.height / 2
        return (0..<count).map { i in
            let a = -Double.pi / 2 + 2 * Double.pi * Double(i) / Double(count)
            return CGPoint(x: cx + radius * cos(a), y: cy + radius * sin(a))
        }
    }
}

/// A linked definition is shared by repeated placements. Flexible placements keep their own joint pose.
struct AssemblyPlacement {
    var offsets = ["0", "0", "0"]
    var flexible = false
    var untilContact = false
    var clearance = "0"
    var turnAxis = 2
    /// Nil selects the typed angle. Keep that draft while trying the presets.
    var turnDegrees: Int? = 0
    var customDegrees = ""
    /// Offset mode can turn around another origin in the same parent frame.
    var pivotReference: Occurrence?
    var usePlacementAxes = false
    /// Turning and translating may use different frames, both sampled before the edit.
    var turnInPlacementAxes = false
    var orientationReference: Occurrence?

    var rotationDegrees: Double? {
        if let turnDegrees { return [-90, 0, 90, 180].contains(turnDegrees) ? Double(turnDegrees) : nil }
        let text = customDegrees.trimmingCharacters(in: .whitespacesAndNewlines)
            .replacingOccurrences(of: "−", with: "-")
            .replacingOccurrences(of: Locale.current.decimalSeparator ?? ".", with: ".")
        guard let value = Double(text), abs(value) < 360 else { return nil }
        return value
    }
    private(set) var absolute = false
    var alternateCoordinates: [String]?

    /// Switching modes preserves both drafts, including partially typed values.
    mutating func setAbsolute(_ enabled: Bool, for copy: Occurrence, units: LengthUnit) {
        guard enabled != absolute, let origin = copy.origin else { return }
        let previous = offsets
        offsets = alternateCoordinates ?? (0..<3).map { units.shown(origin[$0]).description }
        alternateCoordinates = previous
        absolute = enabled
    }

    /// Copy a coordinate once, without adding a joint or changing the other two axes.
    mutating func match(_ axis: Int, of reference: Occurrence, for copy: Occurrence, units: LengthUnit) {
        guard copy.canMatch(reference), let target = reference.origin, let start = copy.origin,
              (0..<3).contains(axis) else { return }
        let value = units.shown(absolute ? target[axis] : target[axis] - start[axis])
        if value.isFinite { offsets[axis] = value.description }
    }

    /// Line up the origins along one parent axis, leaving its draft spacing untouched.
    mutating func align(along axis: Int, with reference: Occurrence, for copy: Occurrence, units: LengthUnit) {
        guard (0..<3).contains(axis) else { return }
        for i in 0..<3 where i != axis {
            match(i, of: reference, for: copy, units: units)
        }
    }

    enum Spacing { case halfway, beyond }

    /// Set all three fields together from the line through two placement origins.
    mutating func space(_ spacing: Spacing, toward reference: Occurrence, from copy: Occurrence, units: LengthUnit) {
        guard copy.canMatch(reference), let start = copy.origin, let target = reference.origin else { return }
        let delta = (target - start) * (spacing == .halfway ? 0.5 : 2.0)
        let values = absolute ? start + delta : delta
        let shown = (0..<3).map { units.shown(values[$0]) }
        guard shown.allSatisfy({ $0.isFinite }) else { return }
        offsets = shown.map { $0.description }
    }

    /// Fine, standard and coarse steps in the design's display units.
    static func steps(_ units: LengthUnit) -> [Decimal] {
        switch units {
        case .mm: [0.1, 1, 10]
        case .cm, .inch: [0.01, 0.1, 1]
        case .m: [0.0001, 0.001, 0.01]
        }
    }

    /// Keep repeated taps exact, including the return to a zero offset.
    func stepped(_ axis: Int, by step: Decimal) -> String? {
        let text = offsets[axis].trimmingCharacters(in: .whitespacesAndNewlines)
        guard let value = Double(text), value.isFinite,
              let start = Decimal(string: text, locale: Locale(identifier: "en_US_POSIX")),
              Double(start.description) == value else { return nil }
        let next = start + step
        guard !next.isNaN, next != start else { return nil }
        return next.description
    }

    func clearanceMM(_ units: LengthUnit) -> Double? {
        guard let value = Double(clearance.trimmingCharacters(in: .whitespacesAndNewlines)) else { return nil }
        let mm = units.millimetres(value)
        return (0...1_000_000).contains(mm) ? mm : nil
    }

    func translation(_ units: LengthUnit, from origin: SIMD3<Double>? = nil) -> [Double]? {
        guard offsets.count == 3, !absolute || origin != nil else { return nil }
        let values = offsets.enumerated().compactMap { i, text -> Double? in
            guard let value = Double(text.trimmingCharacters(in: .whitespacesAndNewlines)) else { return nil }
            var mm = units.millimetres(value)
            if absolute, let origin {
                // Untouched axes must stay exactly still after a display-unit round trip.
                if value == units.shown(origin[i]) { return 0 }
                mm -= origin[i]
            }
            return mm.isFinite ? mm : nil
        }
        return values.count == 3 ? values : nil
    }

    func parentTranslation(_ units: LengthUnit, for copy: Occurrence) -> [Double]? {
        guard let delta = translation(units, from: copy.origin) else { return nil }
        guard usePlacementAxes && !absolute else { return delta }
        guard let axes = copy.placementAxes else { return nil }
        let parent = axes * SIMD3(delta[0], delta[1], delta[2])
        let values = [parent.x, parent.y, parent.z]
        return values.allSatisfy(\.isFinite) ? values : nil
    }

    func duplicate(_ copy: Occurrence, units: LengthUnit) -> (String, [String: Any])? {
        guard copy.component != nil, let delta = parentTranslation(units, for: copy), delta.contains(where: { $0 != 0 }) else { return nil }
        return ("occurrence.copy", ["occurrence": copy.id, "translate": delta])
    }

    func command(_ url: URL, units: LengthUnit, replacing component: Int? = nil, occurrence: Int? = nil) -> (String, [String: Any])? {
        guard Interchange.designExtensions.contains(url.pathExtension.lowercased()) else { return nil }
        if let component {
            var params: [String: Any] = ["component": component, "path": url.path]
            if let occurrence { params["occurrence"] = occurrence }
            return ("component.relink", params)
        }
        guard occurrence == nil else { return nil }
        guard let translation = translation(units) else { return nil }
        return ("component.insert_design", ["path": url.path, "structure": true, "reuse": true,
                                             "flexible": flexible, "translate": translation])
    }
}

/// Keep the action and selected occurrence together for the lifetime of the offset sheet.
struct PlacementEdit: Identifiable {
    enum Action { case move, duplicate }
    let source: Occurrence
    let action: Action
    var id: Int { source.id }

    /// One parent-frame turn about the moving origin. A reflection cannot be matched by rotation.
    func turnToMatch(_ other: Occurrence) -> simd_quatd? {
        guard action == .move, source.canMatch(other),
              let start = source.placementAxes, let target = other.placementAxes else { return nil }
        let relative = target * start.transpose
        guard relative.determinant > 0 else { return nil }
        let turn = simd_quatd(relative).normalized
        guard simd_length(turn.imag) > 1e-10 else { return nil }
        return turn.real < 0 ? -turn : turn
    }

    func command(_ offset: AssemblyPlacement, units: LengthUnit) -> (String, [String: Any])? {
        switch action {
        case .duplicate:
            return offset.duplicate(source, units: units)
        case .move:
            guard !source.grounded, source.component != nil,
                  let delta = offset.parentTranslation(units, for: source) else { return nil }
            var params: [String: Any] = ["occurrence": source.id, "translate": delta, "space": "local"]
            if let other = offset.orientationReference {
                guard !offset.untilContact, let pivot = source.origin, let turn = turnToMatch(other) else { return nil }
                let axis = turn.axis
                params["axis"] = [axis.x, axis.y, axis.z]
                params["origin"] = [pivot.x, pivot.y, pivot.z]
                params["angle"] = turn.angle
            } else if let degrees = offset.rotationDegrees, degrees != 0 {
                guard !offset.untilContact, var pivot = source.origin,
                      (0...2).contains(offset.turnAxis) else { return nil }
                if !offset.absolute, let reference = offset.pivotReference {
                    guard source.canMatch(reference), let origin = reference.origin else { return nil }
                    pivot = origin
                }
                let basis: simd_double3x3
                if offset.turnInPlacementAxes {
                    guard let axes = source.placementAxes else { return nil }
                    basis = axes
                } else {
                    basis = matrix_identity_double3x3
                }
                let axis = basis[offset.turnAxis]
                params["axis"] = [axis.x, axis.y, axis.z]
                params["origin"] = [pivot.x, pivot.y, pivot.z]
                params["angle"] = degrees * .pi / 180
            } else if offset.rotationDegrees == nil || !delta.contains(where: { $0 != 0 }) {
                return nil
            }
            if offset.untilContact {
                guard let clearance = offset.clearanceMM(units) else { return nil }
                params["until_contact"] = ["clearance": clearance]
            }
            return ("occurrence.move", params)
        }
    }

    func feedback(_ response: Any?, units: LengthUnit = .mm, untilContact: Bool = false) -> String? {
        guard action == .move else { return AssemblySource.linkWarnings(response) }
        guard let result = response as? [String: Any], result["occurrence"] as? Int == source.id else {
            return "Couldn’t confirm the placement’s new position."
        }
        if let warning = result["warning"] as? String { return warning }
        if result["reverted"] as? Bool == true { return "A joint returned this placement to its previous position." }
        guard untilContact else { return AssemblySource.linkWarnings(response) }
        guard let stop = result["until_contact"] as? [String: Any],
              let travel = stop["travel_mm"] as? Double, travel.isFinite,
              let unchecked = stop["unchecked"] as? [[String: String]],
              let overlaps = stop["overlapping_at_start"] as? [[String: String]] else {
            return "Couldn’t verify contact. Check the placement before continuing."
        }
        let distance = units.format(travel)
        var lines: [String] = []
        if let pair = stop["stopped_by"] as? [String: String], let body = pair["b"] {
            lines.append("Moved \(distance). Stopped at \(body).")
        } else {
            lines.append("Moved the full \(distance). No checked body stopped the move.")
        }
        if !overlaps.isEmpty { lines.append("Existing overlaps did not stop the move. Check interference.") }
        if !unchecked.isEmpty { lines.append("Contact check incomplete. Unchecked pairs: \(unchecked.count).") }
        if let warnings = AssemblySource.linkWarnings(response) { lines.append(warnings) }
        return lines.joined(separator: "\n")
    }
}

struct AssemblySource: Identifiable {
    let id: Int
    let name: String
    let path: String
    let status: String
    let needsUpdate: Bool
    let sourceURL: URL?
    let movableIDs: Set<Int>?
    private let current: Bool

    func jointMode(_ placement: Occurrence, movable: Bool) -> [String: Any]? {
        // Enabling joints rereads the source. Going rigid only needs the embedded design.
        guard placement.component == id, let movableIDs,
              movableIDs.contains(placement.id) != movable, !movable || current else { return nil }
        return ["component": id, "occurrence": placement.id, "flexible": movable]
    }

    static func list(_ response: Any?) -> [Self] {
        let links = (response as? [String: Any])?["links"] as? [[String: Any]] ?? []
        return links.compactMap { link in
            guard link["importer"] == nil, let id = link["component"] as? Int,
                  let name = link["name"] as? String, let path = link["path"] as? String else { return nil }
            let problem: String?
            switch link["state"] as? String {
            case "missing": problem = "Source missing"
            case "unreadable": problem = "Cannot read source"
            case "not_allowed": problem = "Access blocked"
            default: problem = nil
            }
            let found = link["found"] as? Bool == true
            let changed = link["changed"] as? Bool
            let status: String
            if let problem {
                let reason = link["reason"] as? String ?? ""
                status = reason.isEmpty ? problem : "\(problem). \(reason)"
            } else if !found { status = "Source unavailable. Relink to a saved design." }
            else if let changed { status = changed ? "Update available" : "Up to date" }
            else { status = "Source not checked" }

            // Only use the engine's resolved file. The stored path can be relative to a moved parent.
            var sourceURL: URL?
            if problem == nil, found, changed != nil, let file = link["file"] as? String,
               file.hasPrefix("/"), !file.hasPrefix("//"), !file.contains("\0") {
                let url = URL(fileURLWithPath: file)
                if Interchange.designExtensions.contains(url.pathExtension.lowercased()) { sourceURL = url }
            }
            let flexible = link["structure"] as? Bool == true ? link["flexible"] as? [Int] : nil
            return Self(id: id, name: name, path: path, status: status,
                        needsUpdate: problem == nil && found && changed == true, sourceURL: sourceURL,
                        movableIDs: flexible.map { Set($0) }, current: problem == nil && found && changed == false)
        }
    }

    static func updateIDs(_ sources: [Self], excluding skipped: Set<Int>) -> [Int] {
        sources.compactMap { $0.needsUpdate && !skipped.contains($0.id) ? $0.id : nil }
    }

    static func linkWarnings(_ answer: Any?) -> String? {
        guard let warnings = (answer as? [String: Any])?["warnings"] as? [String], !warnings.isEmpty else { return nil }
        return warnings.joined(separator: "\n")
    }

    static func localFeedback(_ response: Any?) -> String {
        guard let result = response as? [String: Any], let history = result["history"] as? Bool else {
            return "Couldn’t confirm the link was removed."
        }
        var lines = [history ? "Copied the source history into this design." : "Kept the geometry without source history."]
        lines += result["notices"] as? [String] ?? []
        lines += result["warnings"] as? [String] ?? []
        return lines.joined(separator: "\n")
    }

    static func updateFeedback(_ response: Any?) -> String {
        guard let result = response as? [String: Any], let updated = result["updated"] as? [String] else {
            return "Couldn’t confirm which designs were updated."
        }
        let failed = (result["failed"] as? [[String: Any]] ?? []).compactMap { $0["name"] as? String }
        var lines: [String] = []
        if !updated.isEmpty { lines.append("Updated " + updated.joined(separator: ", ") + ".") }
        if !failed.isEmpty { lines.append("Kept saved geometry for " + failed.joined(separator: ", ") + ".") }
        lines += result["warnings"] as? [String] ?? []
        return lines.isEmpty ? "Already up to date." : lines.joined(separator: "\n")
    }
}

/// A BOM refresh and its CSV export must count the same placements.
struct AssemblyBOMOptions: Equatable {
    var levels = "flat"
    var includeSuppressed = false

    func parameters(csv: URL? = nil) -> [String: Any] {
        var params: [String: Any] = ["levels": levels, "show_suppressed_parts": includeSuppressed]
        if let csv {
            params["path"] = csv.path
            params["format"] = "csv"
        }
        return params
    }
}

struct AssemblyPart {
    let item: String
    let name: String
    let quantity: Int
    let quantityText: String

    private static func total(_ row: [String: Any], count: Int) -> String {
        if row["quantity_unknown"] as? String == "mixed" { return "Mixed units" }
        guard let value = row["quantity"] else { return String(count) }
        guard let amount = value as? NSNumber, amount.doubleValue.isFinite else { return "Invalid quantity" }
        let number = amount.stringValue
        let text = number.hasSuffix(".0") ? String(number.dropLast(2)) : number
        switch row["quantity_unit"] as? String {
        case "mm": return text + " mm"
        case "pieces": return text + (amount.doubleValue == 1 ? " piece" : " pieces")
        default: return "Invalid quantity"
        }
    }

    static func list(_ response: Any?) -> [Self] {
        let rows = (response as? [String: Any])?["rows"] as? [[String: Any]] ?? []
        return rows.compactMap { row in
            guard let count = row["count"] as? Int, let definition = row["definition"] as? String else { return nil }
            let number = row["part_number"] as? String ?? ""
            let item = row["item"] as? String ?? (row["item"] as? Int).map(String.init) ?? ""
            return Self(item: item, name: number.isEmpty ? definition : number, quantity: count,
                        quantityText: total(row, count: count))
        }
    }
}

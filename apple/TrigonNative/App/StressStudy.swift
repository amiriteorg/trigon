import CoreGraphics
import Foundation
import simd

/// One load case of a study: the faces it loads and how, and whether the body's own weight
/// counts.
struct LoadCase: Equatable {
    var name: String
    var loaded: [Pick] = []
    var force = 1000.0
    var direction = "-Z"
    /// `force` (newtons, in `direction`) or `pressure` (MPa, pushing into the faces).
    var loadKind = "force"
    var pressure = 1.0
    /// The body's own weight, pulling down Z (the engine's up).
    var gravity = false

    var vector: [Double] {
        let sign: Double = direction.hasPrefix("-") ? -1 : 1
        switch direction.last {
        case "X": return [sign * force, 0, 0]
        case "Y": return [0, sign * force, 0]
        default: return [0, 0, sign * force]
        }
    }

    /// The case's loads as `tc_simulate` takes them, or nil while it loads nothing (or a zero).
    var loads: [[String: Any]]? {
        var loads: [[String: Any]] = []
        if !loaded.isEmpty {
            if loadKind == "pressure" {
                guard pressure != 0 else { return nil }
                loads.append(["faces": loaded.map(\.index), "pressure": pressure])
            } else {
                guard force > 0 else { return nil }
                loads.append(["faces": loaded.map(\.index), "force": vector])
            }
        }
        if gravity { loads.append(["gravity": [0, 0, -9.81]]) }
        return loads.isEmpty ? nil : loads
    }
}

/// A material given by its numbers: stiffness (GPa), Poisson ratio, yield (MPa), density
/// (kg/m³).
struct CustomMaterial: Equatable {
    var stiffnessGPa = 200.0
    var poisson = 0.3
    var yieldMPa = 250.0
    var density = 7850.0
    /// Thermal conductivity, W/(m K).
    var conductivity = 50.0

    /// As the solver takes it (stiffness in MPa).
    var json: [String: Double] {
        ["youngs_modulus": stiffnessGPa * 1000, "poisson_ratio": poisson, "yield_strength": yieldMPa, "density": density,
         "conductivity": conductivity]
    }
}

/// A static stress study being set up: the body (from the first face picked), the faces held
/// fixed, the material, and its load cases (the one shown is `current`; the load's settings
/// below are that case's).
struct StressStudy: Equatable {
    /// The face lists taps go into: the stress study's fixed and loaded faces, and the heat
    /// study's own held and heated ones.
    enum Field: String { case fixed, load, held, heated }
    /// Static stress under the load cases, the natural frequencies (no loads), or steady heat
    /// (the fixed faces held at a temperature, the loaded faces heated).
    enum Kind: String { case stress, modes, heat, buckling }

    var kind = Kind.stress {
        // Taps go into the lists of the study shown.
        didSet {
            if kind == .heat, [.fixed, .load].contains(picking) { picking = .held }
            if kind != .heat, [.held, .heated].contains(picking) { picking = .fixed }
        }
    }
    /// How many natural modes to find.
    var modeCount = 6
    /// A heat study's held faces' temperature (°C) and the power put in through its heated
    /// faces (W).
    var heldCelsius = 20.0
    var watts = 10.0
    /// The heat study's own faces: held at `heldCelsius`, and heated with `watts`.
    var heldFaces: [Pick] = []
    var heatedFaces: [Pick] = []
    /// A stress study's body warmed: to `warmCelsius` all through, or (`warmByHeat`) as the heat
    /// study's set-up warms it; stress-free at 20 °C.
    var warmed = false
    var warmCelsius = 120.0
    var warmByHeat = false
    /// Heat lost to the surrounding air from every face not held: its film coefficient
    /// (W/(m² K); still air about 10) and temperature.
    var airCooled = false
    var filmCoefficient = 10.0
    var airCelsius = 20.0
    /// How well the faces radiate to surroundings at the air's temperature (0 to 1; 0: not).
    var emissivity = 0.0
    /// The heat study followed over time: for `overSeconds`, from `startCelsius` all through.
    var overTime = false
    var overSeconds = 600.0
    var startCelsius = 20.0

    var material = "steel"
    /// The numbers of the Custom material.
    var customMaterial = CustomMaterial()
    var fixed: [Pick] = []
    var cases = [LoadCase(name: "Case 1")]
    var current = 0
    /// Which list a tap on a face goes into.
    var picking: Field = .fixed
    var elements = 20000

    /// The solver's materials (trigon-sim's table), metals first.
    static let materials = ["steel", "stainless", "aluminium", "aluminium_7075", "titanium", "brass", "copper", "cast_iron",
                            "abs", "pla", "petg", "nylon", "polycarbonate", "acetal"]

    /// The material menu's choice for one given by its numbers.
    static let custom = "custom"
    /// The menu: the library, then Custom.
    static var menu: [String] { materials + [custom] }

    /// A material as the menu shows it: "Aluminium 7075", "Cast iron", "PETG", "Custom…".
    static func title(_ material: String) -> String {
        if material == custom { return "Custom…" }
        if ["abs", "pla", "petg"].contains(material) { return material.uppercased() }
        if material == "acetal" { return "Acetal (POM)" }
        let words = material.split(separator: "_").map(String.init)
        return ([words.first?.capitalized ?? ""] + words.dropFirst()).joined(separator: " ")
    }
    static let directions = ["+X", "-X", "+Y", "-Y", "+Z", "-Z"]

    /// The case shown.
    var shown: LoadCase {
        get { cases[min(current, cases.count - 1)] }
        set { cases[min(current, cases.count - 1)] = newValue }
    }
    var loaded: [Pick] { get { shown.loaded } set { shown.loaded = newValue } }
    var force: Double { get { shown.force } set { shown.force = newValue } }
    var direction: String { get { shown.direction } set { shown.direction = newValue } }
    var loadKind: String { get { shown.loadKind } set { shown.loadKind = newValue } }
    var pressure: Double { get { shown.pressure } set { shown.pressure = newValue } }
    var gravity: Bool { get { shown.gravity } set { shown.gravity = newValue } }
    var vector: [Double] { shown.vector }

    /// The body the study is on: the first face picked's.
    var body: Int? { (fixed + cases.flatMap(\.loaded) + heldFaces + heatedFaces).first?.body }

    /// Whether a tap goes into the study: a face, of the study's body once there is one.
    func takes(_ pick: Pick) -> Bool { pick.kind == .face && (body == nil || body == pick.body) }

    /// A tap adds the face to the list being picked, or takes it out when it is in already.
    mutating func toggle(_ pick: Pick) {
        guard takes(pick) else { return }
        let same = { (p: Pick) in p.body == pick.body && p.index == pick.index }
        switch picking {
        case .fixed:
            if let i = fixed.firstIndex(where: same) { fixed.remove(at: i) } else { fixed.append(pick); loaded.removeAll(where: same) }
        case .load:
            if let i = loaded.firstIndex(where: same) { loaded.remove(at: i) } else { loaded.append(pick); fixed.removeAll(where: same) }
        case .held:
            if let i = heldFaces.firstIndex(where: same) { heldFaces.remove(at: i) } else { heldFaces.append(pick); heatedFaces.removeAll(where: same) }
        case .heated:
            if let i = heatedFaces.firstIndex(where: same) { heatedFaces.remove(at: i) } else { heatedFaces.append(pick); heldFaces.removeAll(where: same) }
        }
    }

    /// A new case, a copy of the one shown, and shown.
    mutating func addCase() {
        var c = shown
        var n = cases.count + 1
        while cases.contains(where: { $0.name == "Case \(n)" }) { n += 1 }
        c.name = "Case \(n)"
        cases.append(c)
        current = cases.count - 1
    }

    /// Takes the case shown out (one always remains).
    mutating func removeCase() {
        guard cases.count > 1 else { return }
        cases.remove(at: min(current, cases.count - 1))
        current = min(current, cases.count - 1)
    }

    /// The case shown as `tc_simulate` takes it, or nil while something is missing.
    func json(bodies: [Int: String]) -> [String: Any]? { json(of: shown, bodies: bodies) }

    /// Every case that can run, named, in order.
    func allJSON(bodies: [Int: String]) -> [(name: String, json: [String: Any])] {
        cases.compactMap { c in json(of: c, bodies: bodies).map { (c.name, $0) } }
    }

    /// The natural-frequency study as `trigon.modes` takes it (the fixed faces and the
    /// material; coarser than a stress study, as it solves many times), or nil while nothing
    /// is held.
    func modesJSON(bodies: [Int: String]) -> [String: Any]? {
        guard let b = body, let name = bodies[b], !fixed.isEmpty else { return nil }
        let m: Any = material == Self.custom ? customMaterial.json : material
        return ["body": name, "material": m, "fixed": fixed.map(\.index), "modes": modeCount, "elements": min(elements, 4000)]
    }

    /// The buckling study as `trigon.buckling` takes it: the stress study of the case shown,
    /// with how many buckled shapes to find; nil while it cannot run.
    func bucklingJSON(bodies: [Int: String]) -> [String: Any]? {
        guard var json = json(bodies: bodies) else { return nil }
        json["modes"] = modeCount
        json["elements"] = min(elements, 4000)
        return json
    }

    /// The heat study as `trigon.heat` takes it, or nil while nothing is held nor cooled: its
    /// held faces at `heldCelsius`, its heated faces with `watts`.
    func heatJSON(bodies: [Int: String]) -> [String: Any]? {
        guard let b = body, let name = bodies[b], let setUp = heatSetUp else { return nil }
        let m: Any = material == Self.custom ? customMaterial.json : material
        return setUp.merging(["body": name, "material": m, "elements": elements]) { a, _ in a }
    }

    /// The heat study's own set-up (its faces, temperatures, heat and air), without the body.
    private var heatSetUp: [String: Any]? {
        guard !heldFaces.isEmpty || airCooled || overTime else { return nil }
        let heated: [[String: Any]] = heatedFaces.isEmpty || watts == 0 ? [] : [["faces": heatedFaces.map(\.index), "watts": watts]]
        let held: [[String: Any]] = heldFaces.isEmpty ? [] : [["faces": heldFaces.map(\.index), "celsius": heldCelsius]]
        var json: [String: Any] = ["temperatures": held, "heat": heated]
        if overTime { json["transient"] = ["seconds": overSeconds, "initial_celsius": startCelsius, "steps": 50.0] }
        if airCooled { json["convection"] = ["coefficient": filmCoefficient, "air_celsius": airCelsius, "emissivity": emissivity] }
        return json
    }

    private func json(of c: LoadCase, bodies: [Int: String]) -> [String: Any]? {
        guard let b = body, let name = bodies[b], !fixed.isEmpty else { return nil }
        // Warmed, the body needs no load of its own.
        var thermal: [String: Any]?
        if warmed {
            if warmByHeat {
                guard let setUp = heatSetUp else { return nil }
                thermal = ["reference_celsius": 20.0, "heat": setUp]
            } else {
                thermal = ["reference_celsius": 20.0, "celsius": warmCelsius]
            }
        }
        guard let loads = c.loads ?? (thermal == nil ? nil : []) else { return nil }
        let m: Any = material == Self.custom ? customMaterial.json : material
        var json: [String: Any] = ["body": name, "material": m, "fixed": fixed.map(\.index), "loads": loads, "elements": elements]
        if let thermal { json["thermal"] = thermal }
        return json
    }
}

/// A finished buckling study: the load factors, lowest first (the loads times one buckle the
/// body).
struct BucklingResult: Equatable {
    var factors: [Double] = []
    var elements = 0
    var seconds = 0.0
    var error: String?

    init(error: String) { self.error = error }

    init(json: [String: Any], seconds: Double) {
        factors = (json["factors"] as? [Any] ?? []).compactMap { ($0 as? NSNumber)?.doubleValue }
        elements = (json["elements"] as? NSNumber)?.intValue ?? 0
        self.seconds = seconds
    }

    static func factor(_ f: Double) -> String { "× " + StressResult.figures(f) }
}

/// A finished heat study: the coolest and hottest temperatures (°C).
struct ThermalResult: Equatable {
    var coolest = 0.0
    var hottest = 0.0
    var heatIn = 0.0
    var elements = 0
    var seconds = 0.0
    var error: String?
    /// Over time: each step's time (s) and the hottest temperature then (°C).
    var history: [(Double, Double)] = []

    init(error: String) { self.error = error }

    static func == (a: ThermalResult, b: ThermalResult) -> Bool {
        a.coolest == b.coolest && a.hottest == b.hottest && a.heatIn == b.heatIn && a.elements == b.elements && a.seconds == b.seconds
            && a.error == b.error && a.history.elementsEqual(b.history, by: ==)
    }

    /// The history as points of a chart `size` large: time across from 0, the temperature up
    /// from `from` to the hottest.
    static func chart(_ history: [(Double, Double)], from: Double, size: CGSize) -> [CGPoint] {
        guard let end = history.last?.0, end > 0 else { return [] }
        let top = max(history.map(\.1).max() ?? from, from + 1e-9)
        return history.map { t, v in
            CGPoint(x: t / end * size.width, y: size.height * (1 - (v - from) / (top - from)))
        }
    }

    init(json: [String: Any], seconds: Double) {
        func d(_ k: String) -> Double { (json[k] as? NSNumber)?.doubleValue ?? 0 }
        coolest = d("min_temperature")
        hottest = d("max_temperature")
        heatIn = d("heat_in")
        history = (json["history"] as? [[Any]] ?? []).compactMap { p in
            guard p.count == 2, let t = (p[0] as? NSNumber)?.doubleValue, let v = (p[1] as? NSNumber)?.doubleValue else { return nil }
            return (t, v)
        }
        elements = (json["elements"] as? NSNumber)?.intValue ?? 0
        self.seconds = seconds
    }

    static func celsius(_ t: Double) -> String { String(format: "%.1f °C", t) }
}

/// A finished natural-frequency study: its modes, lowest first.
struct ModalResult: Equatable {
    var frequencies: [Double] = []
    var elements = 0
    var seconds = 0.0
    var error: String?

    init(error: String) { self.error = error }

    init(json: [String: Any], seconds: Double) {
        frequencies = (json["frequencies_hz"] as? [Any] ?? []).compactMap { ($0 as? NSNumber)?.doubleValue }
        elements = (json["elements"] as? NSNumber)?.intValue ?? 0
        self.seconds = seconds
    }

    /// A frequency to three figures, in kHz from a thousand hertz.
    static func hertz(_ f: Double) -> String {
        f >= 1000 ? StressResult.figures(f / 1000, "kHz") : StressResult.figures(f, "Hz")
    }
}

/// A finished study's numbers.
struct StressResult: Equatable {
    var maxStress = 0.0
    var maxDisplacement = 0.0
    var safetyFactor: Double?
    var yield: Double?
    var elements = 0
    var seconds = 0.0
    var error: String?

    init(error: String) { self.error = error }

    /// `value` to three significant figures, without an exponent, then `unit`: a study's numbers
    /// run from a self-weight's micrometres to a bracket's hundreds of MPa.
    static func figures(_ value: Double, _ unit: String = "") -> String {
        let decimals = value == 0 || !value.isFinite ? 0 : min(10, max(0, 2 - Int(floor(log10(abs(value))))))
        let number = String(format: "%.\(decimals)f", value)
        return unit.isEmpty ? number : "\(number) \(unit)"
    }

    /// The worst of several cases' results, by name: the smallest safety factor, or the largest
    /// stress when there are none.
    static func worst(_ results: [String: StressResult]) -> String? {
        let ok = results.filter { $0.value.error == nil }
        if let byFactor = ok.compactMap({ k, r in r.safetyFactor.map { (k, $0) } }).min(by: { $0.1 < $1.1 }) { return byFactor.0 }
        return ok.max { $0.value.maxStress < $1.value.maxStress }?.key
    }

    init(json: [String: Any], seconds: Double) {
        func d(_ k: String) -> Double? { (json[k] as? NSNumber)?.doubleValue }
        maxStress = d("max_von_mises") ?? 0
        maxDisplacement = d("max_displacement") ?? 0
        safetyFactor = d("safety_factor")
        yield = d("yield_strength")
        elements = (json["elements"] as? NSNumber)?.intValue ?? 0
        self.seconds = seconds
    }
}

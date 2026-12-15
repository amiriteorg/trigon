import Foundation

/// The units a design's lengths are shown and typed in (`trigon.units`, saved in the
/// `.trigon` file). Only how lengths read: the design, and everything sent to the engine, stays
/// in millimetres, or carries its unit in text the engine reads ("2 in").
enum LengthUnit: String, CaseIterable, Identifiable, Sendable {
    case mm, cm, m
    case inch = "in"

    var id: String { rawValue }

    /// The engine's name for it, and what follows a number ("2 in").
    var symbol: String { rawValue }

    var title: String {
        switch self {
        case .mm: "Millimetres"
        case .cm: "Centimetres"
        case .m: "Metres"
        case .inch: "Inches"
        }
    }

    /// Millimetres in one of it.
    var millimetresEach: Double {
        switch self {
        case .mm: 1
        case .cm: 10
        case .m: 1000
        case .inch: 25.4
        }
    }

    /// `mm` millimetres in this unit.
    func shown(_ mm: Double) -> Double { mm / millimetresEach }

    /// `value` in this unit, in millimetres.
    func millimetres(_ value: Double) -> Double { value * millimetresEach }

    /// `mm` millimetres as shown, with the unit: two decimals in mm, more for the larger
    /// units, without trailing zeros ("12.35 mm", "1 in", "1.5 m").
    func format(_ mm: Double) -> String {
        let digits: Double = switch self {
        case .mm: 100
        case .cm, .inch: 1000
        case .m: 10000
        }
        let v = (shown(mm) * digits).rounded() / digits
        return "\(String(format: "%g", v == 0 ? 0 : v)) \(symbol)"
    }

    /// `mm` millimetres to the nearest round step of this unit (a quarter inch, half a
    /// centimetre, a centimetre in metres); mm as it is, and a length under a step as it is.
    func round(_ mm: Double) -> Double {
        let step: Double = switch self {
        case .mm: 0
        case .cm: 5
        case .m: 10
        case .inch: 25.4 / 4
        }
        guard step > 0, abs(mm) >= step else { return mm }
        return (mm / step).rounded() * step
    }

    /// A length written as a number with an optional unit ("12", "12 mm", "2 in"), in
    /// millimetres; nil for a formula or anything else.
    static func millimetres(in text: String) -> Double? {
        let t = text.trimmingCharacters(in: .whitespaces)
        guard let m = t.wholeMatch(of: /(-?(?:\d+\.?\d*|\.\d+)(?:e-?\d+)?)\s*(mm|cm|in|m)?/),
              let v = Double(m.1) else { return nil }
        return (m.2.map { LengthUnit(rawValue: String($0)) ?? .mm } ?? .mm).millimetres(v)
    }

    /// An engine input (`expression` and `unit`, as `timeline.inspect` gives them) as the
    /// inspector shows it: a plain length in this unit, without the unit (the label says it);
    /// a formula, or anything not a length, as the engine wrote it.
    func inspected(_ expression: String, unit: String) -> (expression: String, unit: String) {
        guard unit == "mm", let mm = Self.millimetres(in: expression) else { return (expression, unit) }
        let digits: Double = switch self {
        case .mm: 1000
        case .cm, .inch: 10000
        case .m: 100000
        }
        let v = (shown(mm) * digits).rounded() / digits
        return (String(format: "%g", v == 0 ? 0 : v), symbol)
    }

    /// What the inspector sends for `text` typed against an input in `unit`: a bare number
    /// for a length is in this unit ("2" → "2 in"); anything else as typed.
    func typed(_ text: String, unit: String) -> String {
        let t = text.trimmingCharacters(in: .whitespaces)
        guard unit == "mm", Double(t) != nil else { return t }
        return "\(t) \(symbol)"
    }

    /// A small length (a study's displacement) to three significant figures in this unit.
    func figures(_ mm: Double) -> String { StressResult.figures(shown(mm), symbol) }

    /// The engine's name; millimetres for anything else.
    init(engine: String?) { self = LengthUnit(rawValue: engine ?? "") ?? .mm }

    /// The units the open design is shown in: set by the document whenever it is read, and the
    /// default wherever a length is shown or typed.
    nonisolated(unsafe) static var shown: LengthUnit = .mm
}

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

    /// The engine's name; millimetres for anything else.
    init(engine: String?) { self = LengthUnit(rawValue: engine ?? "") ?? .mm }

    /// The units the open design is shown in: set by the document whenever it is read, and the
    /// default wherever a length is shown or typed.
    nonisolated(unsafe) static var shown: LengthUnit = .mm
}

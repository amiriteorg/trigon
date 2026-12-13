import Foundation

/// A virtual wind tunnel run being set up: the bodies (tapped, in order), the fluid, its
/// speed and the way it moves, and how fine a lattice (Quick or Fine).
struct WindStudy: Equatable {
    var bodies: [Int] = []
    var fluid = "air"
    var speed = 10.0
    var direction = "+X"
    var fine = false

    static let fluids = ["air", "water"]

    /// Any face or edge of a body picks it; a second tap lets it go.
    func takes(_ pick: Pick) -> Bool { pick.kind == .face || pick.kind == .edge }
    mutating func toggle(_ pick: Pick) {
        if let i = bodies.firstIndex(of: pick.body) { bodies.remove(at: i) } else { bodies.append(pick.body) }
    }

    var vector: [Double] {
        let sign: Double = direction.hasPrefix("-") ? -1 : 1
        switch direction.last {
        case "Y": return [0, sign, 0]
        case "Z": return [0, 0, sign]
        default: return [sign, 0, 0]
        }
    }

    /// The run as `trigon.wind_tunnel` takes it, or nil while no body is picked.
    func json(bodies names: [Int: String]) -> [String: Any]? {
        let picked = bodies.compactMap { names[$0] }
        guard !picked.isEmpty, speed > 0 else { return nil }
        return ["bodies": picked, "fluid": fluid, "speed": speed, "direction": vector,
                "cells": fine ? 1_000_000 : 200_000, "flow_times": fine ? 20.0 : 12.0]
    }
}

/// A finished run's numbers.
struct WindResult: Equatable {
    var drag = 0.0
    var lift = 0.0
    var dragCoefficient = 0.0
    var liftCoefficient = 0.0
    var reynolds = 0.0
    var converged = false
    var seconds = 0.0
    var error: String?

    init(error: String) { self.error = error }

    init(json: [String: Any], seconds: Double) {
        func d(_ k: String) -> Double { (json[k] as? NSNumber)?.doubleValue ?? 0 }
        drag = d("drag_n"); lift = d("lift_n")
        dragCoefficient = d("drag_coefficient"); liftCoefficient = d("lift_coefficient")
        reynolds = d("reynolds")
        converged = json["converged"] as? Bool ?? false
        self.seconds = seconds
    }
}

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
    func takes(_ pick: Pick) -> Bool { pick.kind == .body || pick.kind == .face || pick.kind == .edge }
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
    var slice: FlowSlice?
    var error: String?

    init(error: String) { self.error = error }

    init(json: [String: Any], seconds: Double) {
        func d(_ k: String) -> Double { (json[k] as? NSNumber)?.doubleValue ?? 0 }
        drag = d("drag_n"); lift = d("lift_n")
        dragCoefficient = d("drag_coefficient"); liftCoefficient = d("lift_coefficient")
        reynolds = d("reynolds")
        converged = json["converged"] as? Bool ?? false
        self.seconds = seconds
        slice = (json["slice"] as? [String: Any]).flatMap(FlowSlice.init(json:))
    }
}

/// The air's speed on a plane along the flow through the bodies, as the engine samples it:
/// `columns` × `rows`, the engine's rows going up, no air where the part is.
struct FlowSlice: Equatable {
    var columns: Int
    var rows: Int
    var width: Double
    var height: Double
    var speed: [Double]
    var fluid: [Bool]

    /// What the part looks like on the slice: the app's graphite.
    static let solid: [UInt8] = [40, 40, 45, 255]

    init?(json: [String: Any]) {
        let n = (json["samples"] as? [NSNumber])?.map(\.intValue) ?? []
        speed = (json["speed"] as? [NSNumber])?.map(\.doubleValue) ?? []
        fluid = json["fluid"] as? [Bool] ?? []
        guard n.count == 2, n[0] > 0, n[1] > 0, speed.count == n[0] * n[1], fluid.count == speed.count else { return nil }
        columns = n[0]; rows = n[1]
        width = (json["width"] as? NSNumber)?.doubleValue ?? 1
        height = (json["height"] as? NSNumber)?.doubleValue ?? 1
    }

    /// The fastest air on the slice, m/s: the top of its scale.
    var top: Double { zip(speed, fluid).filter(\.1).map(\.0).max() ?? 0 }

    /// RGBA, row by row from the top: the speed from blue (still) to red (the fastest), on the
    /// viewport's ramp for a study's results.
    func pixels() -> [UInt8] {
        let scale = max(top, .leastNonzeroMagnitude)
        var out = [UInt8]()
        out.reserveCapacity(columns * rows * 4)
        for y in (0..<rows).reversed() {
            for x in 0..<columns {
                let k = y * columns + x
                out += fluid[k] ? Self.colour(speed[k] / scale) : Self.solid
            }
        }
        return out
    }

    /// The viewport's result ramp (Shaders.metal): blue, cyan, green, yellow, red.
    static func colour(_ t: Double) -> [UInt8] {
        let stops: [[Double]] = [[0.10, 0.25, 0.90], [0.05, 0.75, 0.95], [0.20, 0.85, 0.30], [0.98, 0.85, 0.15], [0.90, 0.15, 0.10]]
        let x = min(max(t, 0), 1) * 4
        let k = min(Int(x), 3), f = x - Double(k)
        return (0..<3).map { UInt8((stops[k][$0] + (stops[k + 1][$0] - stops[k][$0]) * f) * 255) } + [255]
    }
}

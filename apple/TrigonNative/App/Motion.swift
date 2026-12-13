import Foundation

/// The Animation workspace's motion study: one joint driven from a value to another over the
/// clip, saved in the design as the study `Motion` (degrees for a turn, millimetres for a slide).
struct MotionSetup: Equatable {
    var joint = ""
    var from = 0.0
    var to = 90.0

    static let study = "Motion"

    /// `motion.study`'s parameters for a clip of `steps`: a new study, or the design's edited.
    func command(steps: Int, existing: Bool) -> (String, [String: Any])? {
        guard !joint.isEmpty, steps > 0 else { return nil }
        var p: [String: Any] = ["steps": steps, "keys": [["joint": joint, "points": [[0, from], [steps, to]]]]]
        if existing { p["study"] = Self.study } else { p["name"] = Self.study }
        return ("motion.study", p)
    }

    /// Whether `motion.list`'s answer has the study.
    static func exists(in list: Any?) -> Bool {
        ((list as? [String: Any])?["studies"] as? [[String: Any]] ?? []).contains { $0["name"] as? String == study }
    }
}

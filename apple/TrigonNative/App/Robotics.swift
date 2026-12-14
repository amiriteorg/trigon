import Foundation

/// A joint of the robot as the Robotics workspace drives it: its value, unit and limits.
struct RobotJoint: Identifiable, Equatable {
    let name: String
    /// revolute, slider, cylindrical, …
    let type: String
    var value: Double
    /// deg or mm.
    let unit: String
    let lower: Double?
    let upper: Double?
    var id: String { name }

    /// The range a slider offers: the limits, or a turn either way (or ±500 mm) without them.
    var range: ClosedRange<Double> {
        let lo = lower ?? (unit == "deg" ? -180 : -500), hi = upper ?? (unit == "deg" ? 180 : 500)
        return min(lo, hi)...max(lo, hi, min(lo, hi) + 1e-6)
    }

    /// The joints that move (rigid ones hold), from `joint.list`.
    static func all(_ json: [String: Any]) -> [RobotJoint] {
        (json["joints"] as? [[String: Any]] ?? []).compactMap { j in
            guard let name = j["name"] as? String, let type = j["type"] as? String, type != "rigid",
                  let v = (j["values"] as? [[String: Any]])?.first else { return nil }
            let limits = (v["limits"] as? [NSNumber])?.map(\.doubleValue)
            return RobotJoint(name: name, type: type, value: (v["value"] as? NSNumber)?.doubleValue ?? 0, unit: v["unit"] as? String ?? "",
                              lower: limits?.first, upper: limits?.count == 2 ? limits?[1] : nil)
        }
    }

    /// Drives the joint to `value` (one undo step).
    func drive(to value: Double) -> (String, [String: Any]) { ("joint.drive", ["joint": name, "value": value]) }
}

/// A dynamic run of the robot: the joints simulated and each frame's time and joint values.
struct RobotRun: Equatable {
    struct Frame: Equatable {
        let time: Double
        let values: [String: Double]
    }
    var joints: [String] = []
    var frames: [Frame] = []
    var impacts = 0

    init() {}

    /// `trigon.robot_run`'s answer.
    init(_ json: [String: Any]) {
        joints = json["joints"] as? [String] ?? []
        impacts = json["impacts"] as? Int ?? 0
        frames = (json["frames"] as? [[String: Any]] ?? []).compactMap { f in
            guard let time = (f["time"] as? NSNumber)?.doubleValue else { return nil }
            let values = (f["values"] as? [String: Any] ?? [:]).compactMapValues { ($0 as? NSNumber)?.doubleValue }
            return Frame(time: time, values: values)
        }
    }

    var duration: Double { frames.last?.time ?? 0 }

    /// The frame at `time` (the last one at or before it).
    func frame(at time: Double) -> Frame? {
        frames.last { $0.time <= time + 1e-9 } ?? frames.first
    }

    /// The run, `seconds` long, sampled `frames` times, under gravity or without.
    static func command(seconds: Double, frames: Int = 60, gravity: Bool) -> (String, [String: Any]) {
        ("trigon.robot_run", ["duration": seconds, "frames": frames, "gravity": gravity])
    }

    /// Shows a frame (no undo step; `trigon.motion_rest` puts the design back).
    static func pose(_ frame: Frame) -> (String, [String: Any]) { ("trigon.robot_pose", ["values": frame.values]) }
}

/// Robots in and out: URDF in; URDF, SDF (Gazebo) and MJCF (MuJoCo) out.
enum RobotFile: String, CaseIterable, Identifiable {
    case urdf = "URDF", sdf = "SDF", mjcf = "MJCF"
    var id: String { rawValue }

    static func importURDF(_ path: String) -> (String, [String: Any]) { ("trigon.import_urdf", ["path": path]) }

    /// What to tell after an import: nil when it all came in; else what was left out.
    static func imported(_ answer: Any?) -> String? {
        guard let a = answer as? [String: Any], let notes = a["warnings"] as? [String], !notes.isEmpty else { return nil }
        let links = a["links"] as? Int ?? 0, joints = a["joints"] as? Int ?? 0
        let name = a["robot"] as? String ?? "The robot"
        return "\(name): \(links) link\(links == 1 ? "" : "s"), \(joints) joint\(joints == 1 ? "" : "s"). Left out: \(notes.joined(separator: "; "))."
    }

    /// The export into `folder`: URDF and MJCF as a file there (with their meshes beside it),
    /// SDF as the model folder itself.
    func export(name: String, in folder: URL) -> (String, [String: Any]) {
        switch self {
        case .urdf: ("file.export_urdf", ["path": folder.appendingPathComponent("\(name).urdf").path])
        case .sdf: ("file.export_sdf", ["path": folder.appendingPathComponent(name).path])
        case .mjcf: ("file.export_mjcf", ["path": folder.appendingPathComponent("\(name).xml").path])
        }
    }
}

/// Plays a robot's run back in real time, pose by pose, and stops it cleanly: no pose lands
/// after a stop (it would come after the rest and leave the robot posed), and what comes
/// next waits for the playback to end and the design to rest.
@MainActor
final class RobotPlayer: ObservableObject {
    @Published private(set) var run: RobotRun?
    @Published private(set) var time: Double?
    @Published private(set) var running = false
    private var task: Task<Void, Never>?
    private let pose: (RobotRun.Frame) async -> Void
    private let rest: () async -> Void

    init(pose: @escaping (RobotRun.Frame) async -> Void, rest: @escaping () async -> Void) {
        self.pose = pose
        self.rest = rest
    }

    /// Runs `simulate` (from the design at rest) and plays what it gives back; `failed` when
    /// it gives nothing.
    func play(_ simulate: @escaping () async -> RobotRun?, failed: @escaping () -> Void = {}) {
        let settled = stop(rest: true)
        running = true
        task = Task {
            await settled.value
            guard !Task.isCancelled else { return }
            guard let result = await simulate() else {
                failed()
                if !Task.isCancelled { running = false }
                return
            }
            run = result
            let clock = ContinuousClock(), began = clock.now
            for frame in result.frames {
                if Task.isCancelled { break }
                let due = began + .milliseconds(Int(frame.time * 1000))
                if clock.now < due { try? await Task.sleep(until: due, clock: clock) }
                // Stopped while waiting: no pose after the stop.
                if Task.isCancelled { break }
                await pose(frame)
                time = frame.time
            }
            // A stopped playback leaves `running` to whatever stopped it (a new run may have begun).
            if !Task.isCancelled { running = false }
        }
    }

    /// Stops the playback; with `rest`, the design goes back to where it was before the run.
    /// The task returned ends once the playback has ended and the design has rested.
    @discardableResult
    func stop(rest resting: Bool) -> Task<Void, Never> {
        let playing = task
        playing?.cancel()
        task = nil
        running = false
        let rests = resting && run != nil
        if rests {
            run = nil
            time = nil
        }
        let rest = self.rest
        return Task {
            await playing?.value
            if rests { await rest() }
        }
    }
}

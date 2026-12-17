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

    /// Joints whose value differs from zero by more than `epsilon` (ready for `Zero All`).
    static func nonZero(_ joints: [RobotJoint], epsilon: Double = 0.05) -> [RobotJoint] {
        joints.filter { abs($0.value) > epsilon }
    }
}

/// Feetech serial bus smart servo hardware variant for buildable starter robots.
enum RobotServo: String, CaseIterable, Identifiable {
    case sts3215 = "sts3215"
    case sts3250 = "sts3250"

    var id: String { rawValue }

    var title: String {
        switch self {
        case .sts3215: "STS3215"
        case .sts3250: "STS3250"
        }
    }

    var spec: String {
        switch self {
        case .sts3215: "Feetech STS3215 · 30 kg·cm · PA+GF"
        case .sts3250: "Feetech STS3250 · 50 kg·cm · CNC Al"
        }
    }

    /// 12V stall torque (N·m).
    var stallTorqueNm: Double {
        switch self {
        case .sts3215: 2.94
        case .sts3250: 4.90
        }
    }

    /// Continuous rated torque (N·m, 1/3 stall per Feetech datasheet).
    var ratedTorqueNm: Double { stallTorqueNm / 3.0 }

    /// Evaluates `peakTorqueNm` against this servo's rated and stall limits.
    func torqueMargin(peakTorqueNm: Double) -> (pctOfRated: Double, pctOfStall: Double, withinRated: Bool) {
        let pctRated = ratedTorqueNm > 0 ? (peakTorqueNm / ratedTorqueNm) * 100.0 : 0
        let pctStall = stallTorqueNm > 0 ? (peakTorqueNm / stallTorqueNm) * 100.0 : 0
        return (pctRated, pctStall, peakTorqueNm <= ratedTorqueNm + 1e-9)
    }
}

/// Built-in articulated robots anyone can build and simulate in one tap.
enum RobotPreset: String, CaseIterable, Identifiable {
    case so101 = "so-101"
    case microduck = "microduck"

    var id: String { rawValue }

    var title: String {
        switch self {
        case .so101: "SO-101 Arm"
        case .microduck: "MicroDuck"
        }
    }

    var detail: String {
        switch self {
        case .so101: "6-DOF arm"
        case .microduck: "14-DOF biped"
        }
    }

    /// The motion preset that best showcases this robot.
    var defaultMotion: RobotMotion {
        switch self {
        case .so101: .pickAndPlace
        case .microduck: .walkGait
        }
    }

    /// Builds this robot in the active document (`clear: true` replaces an existing scene).
    func build(servo: RobotServo = .sts3215, clear: Bool = false) -> (String, [String: Any]) {
        ("trigon.robot_build", ["preset": rawValue, "servo": servo.rawValue, "clear": clear])
    }
}

/// Actuated or passive motion profiles for `trigon.robot_run`.
enum RobotMotion: String, CaseIterable, Identifiable {
    case auto = "auto"
    case pickAndPlace = "pick_and_place"
    case walkGait = "walk_gait"
    case wave = "wave"
    case headBob = "head_bob"
    case gravityDrop = "gravity_drop"

    var id: String { rawValue }

    var title: String {
        switch self {
        case .auto: "Auto"
        case .pickAndPlace: "Pick & Place"
        case .walkGait: "Walk Gait"
        case .wave: "Wave"
        case .headBob: "Head Bob"
        case .gravityDrop: "Gravity Drop"
        }
    }
}

/// A dynamic run of the robot: the joints simulated, each frame's time and joint values, and
/// peak joint torque and power readouts.
struct RobotRun: Equatable {
    struct Frame: Equatable {
        let time: Double
        let values: [String: Double]
    }
    struct JointLoad: Identifiable, Equatable {
        let name: String
        let peakTorqueNm: Double
        var id: String { name }
    }
    var joints: [String] = []
    var frames: [Frame] = []
    var impacts = 0
    var preset: String?
    var peakTorqueNm = 0.0
    var peakPowerW = 0.0
    var jointLoads: [JointLoad] = []

    init() {}

    /// `trigon.robot_run`'s answer.
    init(_ json: [String: Any]) {
        joints = json["joints"] as? [String] ?? []
        impacts = json["impacts"] as? Int ?? 0
        preset = json["preset"] as? String
        if let summary = json["summary"] as? [String: Any] {
            peakTorqueNm = (summary["peak_torque_nm"] as? NSNumber)?.doubleValue ?? 0
            peakPowerW = (summary["peak_power_w"] as? NSNumber)?.doubleValue ?? 0
            var perJoint: [String: Double] = [:]
            for j in summary["joints"] as? [[String: Any]] ?? [] {
                if let name = j["name"] as? String, let t = (j["max_torque_nm"] as? NSNumber)?.doubleValue {
                    perJoint[name] = max(perJoint[name] ?? 0, t)
                }
            }
            for d in summary["drives"] as? [[String: Any]] ?? [] {
                if let name = d["name"] as? String, let e = (d["max_effort_nm"] as? NSNumber)?.doubleValue {
                    perJoint[name] = max(perJoint[name] ?? 0, e)
                }
            }
            jointLoads = perJoint.map { JointLoad(name: $0.key, peakTorqueNm: $0.value) }
                .filter { $0.peakTorqueNm > 1e-4 }
                .sorted { $0.peakTorqueNm == $1.peakTorqueNm ? $0.name < $1.name : $0.peakTorqueNm > $1.peakTorqueNm }
        }
        frames = (json["frames"] as? [[String: Any]] ?? []).compactMap { f in
            guard let time = (f["time"] as? NSNumber)?.doubleValue else { return nil }
            let values = (f["values"] as? [String: Any] ?? [:]).compactMapValues { ($0 as? NSNumber)?.doubleValue }
            return Frame(time: time, values: values)
        }
    }

    /// The highest-loaded joint from this run, if any carried measurable torque.
    var heaviestJoint: JointLoad? { jointLoads.first }

    var duration: Double { frames.last?.time ?? 0 }

    /// The frame at `time` (the last one at or before it).
    func frame(at time: Double) -> Frame? {
        frames.last { $0.time <= time + 1e-9 } ?? frames.first
    }

    /// The run, `seconds` long, sampled `frames` times, under gravity or without, optionally
    /// driven by an actuated motion `preset`.
    static func command(seconds: Double, frames: Int = 60, gravity: Bool, preset: RobotMotion? = nil) -> (String, [String: Any]) {
        var params: [String: Any] = ["duration": seconds, "frames": frames, "gravity": gravity]
        if let preset {
            params["preset"] = preset.rawValue
            params["step"] = 0.002
        }
        return ("trigon.robot_run", params)
    }

    /// Shows a frame (no undo step; `trigon.motion_rest` puts the design back).
    static func pose(_ frame: Frame) -> (String, [String: Any]) { ("trigon.robot_pose", ["values": frame.values]) }
}

/// Exact 3D B-rep clearance & servo torque margin audit (`trigon.robot_audit`).
struct RobotAudit: Equatable {
    let clear: Bool
    let collisionCount: Int
    let totalOverlapMm3: Double
    let posesChecked: Int
    let worstPair: String?
    let servoCode: String?
    let pctOfRated: Double?
    let withinRated: Bool?

    init(_ json: [String: Any]) {
        clear = json["clear"] as? Bool ?? false
        collisionCount = json["collision_count"] as? Int ?? 0
        totalOverlapMm3 = (json["total_overlap_mm3"] as? NSNumber)?.doubleValue ?? 0
        posesChecked = json["poses_checked"] as? Int ?? 1
        if let first = (json["collisions"] as? [[String: Any]])?.first,
           let a = first["link_a"] as? String, let b = first["link_b"] as? String {
            worstPair = "\(a) ↔ \(b)"
        } else {
            worstPair = nil
        }
        if let margin = json["servo_margin"] as? [String: Any] {
            servoCode = (margin["servo"] as? String)?.uppercased()
            pctOfRated = (margin["pct_of_rated"] as? NSNumber)?.doubleValue
            withinRated = margin["within_rated"] as? Bool
        } else {
            servoCode = nil
            pctOfRated = nil
            withinRated = nil
        }
    }

    /// Builds a `trigon.robot_audit` query checking inter-link B-rep clearance across `samples` poses.
    static func command(preset: RobotMotion, servo: RobotServo, samples: Int = 5) -> (String, [String: Any]) {
        ("trigon.robot_audit", ["preset": preset.rawValue, "servo": servo.rawValue, "samples": max(samples, 1)])
    }

    var headline: String {
        if clear {
            return "Clear · 0 clashes (\(posesChecked) pose\(posesChecked == 1 ? "" : "s"))"
        }
        return "\(collisionCount) clash\(collisionCount == 1 ? "" : "es") · \(String(format: "%.1f", totalOverlapMm3)) mm³"
    }

    var detail: String? {
        if !clear, let worstPair {
            return "Worst: \(worstPair)"
        }
        if let pct = pctOfRated, let code = servoCode {
            return String(format: "Peak load %.0f%% rated (%@)", pct, code)
        }
        return nil
    }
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

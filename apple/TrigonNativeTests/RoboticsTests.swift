import XCTest

/// The Robotics workspace: joints to drive, a run played back frame by frame, robots in and
/// out. trigon-core's `a_urdf_robot_imports`, `a_robot_runs_and_poses` and
/// `a_robot_round_trips_through_urdf` run what it sends.
final class RoboticsTests: XCTestCase {
    func testJointsFromTheJointList() throws {
        let json: [String: Any] = ["joints": [
            ["name": "shoulder", "type": "revolute", "values": [["value": 30.0, "unit": "deg", "limits": [-90.0, 90.0]]]],
            ["name": "slide", "type": "slider", "values": [["value": 0.0, "unit": "mm", "limits": [0.0, 50.0]]]],
            ["name": "wrist", "type": "revolute", "values": [["value": 5.0, "unit": "deg"]]],
            ["name": "weld", "type": "rigid", "values": [[String: Any]]()],
        ]]
        let joints = RobotJoint.all(json)
        XCTAssertEqual(joints.map(\.name), ["shoulder", "slide", "wrist"], "rigid joints hold, no slider")
        XCTAssertEqual(joints[0].range, -90...90)
        XCTAssertEqual(joints[1].range, 0...50)
        XCTAssertEqual(joints[2].range, -180...180, "no limits: a turn either way")
        let (name, p) = joints[0].drive(to: 45)
        XCTAssertEqual(name, "joint.drive"); XCTAssertEqual(p["value"] as? Double, 45)
    }

    func testARunPlaysBackFrameByFrame() throws {
        let run = RobotRun(["joints": ["shoulder"], "impacts": 1, "frames": [
            ["time": 0.0, "values": ["shoulder": 30.0]], ["time": 0.5, "values": ["shoulder": 70.0]], ["time": 1.0, "values": ["shoulder": 90.0]],
        ]])
        XCTAssertEqual(run.duration, 1)
        XCTAssertEqual(run.frame(at: 0.7)?.values["shoulder"], 70)
        XCTAssertEqual(run.frame(at: 5)?.values["shoulder"], 90)
        XCTAssertEqual(run.impacts, 1)
        let (pose, p) = RobotRun.pose(try XCTUnwrap(run.frames.last))
        XCTAssertEqual(pose, "trigon.robot_pose"); XCTAssertEqual(p["values"] as? [String: Double], ["shoulder": 90])
        let (name, q) = RobotRun.command(seconds: 2, gravity: false)
        XCTAssertEqual(name, "trigon.robot_run"); XCTAssertEqual(q["gravity"] as? Bool, false)
    }

    func testRobotsInAndOut() {
        XCTAssertEqual(RobotFile.importURDF("/r/arm.urdf").0, "trigon.import_urdf")
        let folder = URL(fileURLWithPath: "/tmp/out")
        XCTAssertEqual(RobotFile.urdf.export(name: "Arm", in: folder).1["path"] as? String, "/tmp/out/Arm.urdf")
        XCTAssertEqual(RobotFile.sdf.export(name: "Arm", in: folder).1["path"] as? String, "/tmp/out/Arm")
        XCTAssertEqual(RobotFile.mjcf.export(name: "Arm", in: folder).0, "file.export_mjcf")
    }

    /// What an import left out is said, not dropped: the robot's name, counts and each note.
    func testAnImportsNotesAreSaid() {
        let answer: [String: Any] = ["robot": "arm", "links": 3, "joints": 1,
                                     "warnings": ["tool: mesh tool.stl was not found beside the URDF", "joint j: a floating joint is left out"]]
        let said = RobotFile.imported(answer)
        XCTAssertEqual(said, "arm: 3 links, 1 joint. Left out: tool: mesh tool.stl was not found beside the URDF; joint j: a floating joint is left out.")
        XCTAssertNil(RobotFile.imported(["robot": "arm", "links": 3, "joints": 2, "warnings": [String]()]))
        XCTAssertNil(RobotFile.imported(nil))
    }

    /// Starter robots (SO-101, MicroDuck), actuated motion presets, and peak torque/power readouts.
    func testStarterRobotsAndActuatedRuns() throws {
        let (cmd, p) = RobotPreset.so101.build(servo: .sts3250, clear: true)
        XCTAssertEqual(cmd, "trigon.robot_build")
        XCTAssertEqual(p["preset"] as? String, "so-101")
        XCTAssertEqual(p["servo"] as? String, "sts3250")
        XCTAssertEqual(p["clear"] as? Bool, true)
        XCTAssertEqual(RobotPreset.microduck.build().1["servo"] as? String, "sts3215")
        XCTAssertEqual(RobotPreset.microduck.defaultMotion, .walkGait)

        let (runCmd, runParams) = RobotRun.command(seconds: 2.0, frames: 60, gravity: true, preset: .walkGait)
        XCTAssertEqual(runCmd, "trigon.robot_run")
        XCTAssertEqual(runParams["preset"] as? String, "walk_gait")
        XCTAssertEqual(runParams["step"] as? Double, 0.002)

        let run = RobotRun([
            "preset": "pick_and_place",
            "joints": ["shoulder_pan", "elbow_flex"],
            "impacts": 0,
            "summary": [
                "peak_torque_nm": 0.64,
                "peak_power_w": 2.45,
                "joints": [
                    ["name": "shoulder_pan", "max_torque_nm": 0.22],
                    ["name": "elbow_flex", "max_torque_nm": 0.64],
                ],
            ],
            "frames": [["time": 0.0, "values": ["shoulder_pan": 0.0]]],
        ])
        XCTAssertEqual(run.preset, "pick_and_place")
        XCTAssertEqual(run.peakTorqueNm, 0.64, accuracy: 1e-9)
        XCTAssertEqual(run.peakPowerW, 2.45, accuracy: 1e-9)
        XCTAssertEqual(run.heaviestJoint?.name, "elbow_flex")
        XCTAssertEqual(run.heaviestJoint?.peakTorqueNm ?? 0, 0.64, accuracy: 1e-9)
    }

    /// Feetech STS3215 / STS3250 torque margin, B-rep clearance audit parsing, and Zero All helper.
    func testServoTorqueMarginAuditAndZeroAll() {
        let m3215 = RobotServo.sts3215.torqueMargin(peakTorqueNm: 0.49)
        XCTAssertEqual(m3215.pctOfRated, 50.0, accuracy: 0.1)
        XCTAssertTrue(m3215.withinRated)
        let over = RobotServo.sts3215.torqueMargin(peakTorqueNm: 1.47)
        XCTAssertEqual(over.pctOfRated, 150.0, accuracy: 0.1)
        XCTAssertFalse(over.withinRated)
        let m3250 = RobotServo.sts3250.torqueMargin(peakTorqueNm: 1.47)
        XCTAssertTrue(m3250.withinRated)

        let (auditCmd, auditParams) = RobotAudit.command(preset: .walkGait, servo: .sts3250, samples: 7)
        XCTAssertEqual(auditCmd, "trigon.robot_audit")
        XCTAssertEqual(auditParams["preset"] as? String, "walk_gait")
        XCTAssertEqual(auditParams["servo"] as? String, "sts3250")
        XCTAssertEqual(auditParams["samples"] as? Int, 7)

        let clearAudit = RobotAudit([
            "clear": true,
            "collision_count": 0,
            "total_overlap_mm3": 0.0,
            "poses_checked": 5,
            "collisions": [[String: Any]](),
            "servo_margin": ["servo": "sts3215", "pct_of_rated": 37.0, "within_rated": true],
        ])
        XCTAssertTrue(clearAudit.clear)
        XCTAssertEqual(clearAudit.headline, "Clear · 0 clashes (5 poses)")
        XCTAssertEqual(clearAudit.detail, "Peak load 37% rated (STS3215)")

        let clashAudit = RobotAudit([
            "clear": false,
            "collision_count": 2,
            "total_overlap_mm3": 14.25,
            "poses_checked": 5,
            "collisions": [["link_a": "forearm_link", "link_b": "wrist_link", "volume_mm3": 10.0]],
        ])
        XCTAssertFalse(clashAudit.clear)
        XCTAssertEqual(clashAudit.headline, "2 clashes · 14.2 mm³")
        XCTAssertEqual(clashAudit.detail, "Worst: forearm_link ↔ wrist_link")

        let joints = [
            RobotJoint(name: "a", type: "revolute", value: 0.0, unit: "deg", lower: -90, upper: 90),
            RobotJoint(name: "b", type: "revolute", value: 22.5, unit: "deg", lower: -90, upper: 90),
        ]
        XCTAssertEqual(RobotJoint.nonZero(joints).map(\.name), ["b"])
    }
}

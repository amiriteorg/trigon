import XCTest

final class MotionTests: XCTestCase {
    /// The study the Animation workspace saves: the joint keyed from its start at step 0 to its
    /// end at the last step; made once by name, edited after; nothing without a joint.
    func testTheStudySent() throws {
        XCTAssertNil(MotionSetup().command(steps: 72, existing: false), "no joint chosen")
        let m = MotionSetup(joint: "Hinge", from: -10, to: 80)
        var (name, p) = try XCTUnwrap(m.command(steps: 72, existing: false))
        XCTAssertEqual(name, "motion.study")
        XCTAssertEqual(p["name"] as? String, "Motion"); XCTAssertNil(p["study"])
        XCTAssertEqual(p["steps"] as? Int, 72)
        let key = try XCTUnwrap((p["keys"] as? [[String: Any]])?.first)
        XCTAssertEqual(key["joint"] as? String, "Hinge")
        let points = (key["points"] as? [[Any]])?.map { $0.compactMap { ($0 as? NSNumber)?.doubleValue } }
        XCTAssertEqual(points, [[0, -10], [72, 80]])
        XCTAssertTrue((key["points"] as? [[Any]])?.first?.first is Int, "a step is a whole number")
        (name, p) = try XCTUnwrap(m.command(steps: 48, existing: true))
        XCTAssertEqual(p["study"] as? String, "Motion"); XCTAssertNil(p["name"])
        XCTAssertTrue(MotionSetup.exists(in: ["studies": [["name": "Motion", "steps": 72]]]))
        XCTAssertFalse(MotionSetup.exists(in: ["studies": [["name": "Other"]]]))
        XCTAssertFalse(MotionSetup.exists(in: nil))
    }
}

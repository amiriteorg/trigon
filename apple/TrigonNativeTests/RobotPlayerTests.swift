import XCTest

/// Robot playback stops cleanly: nothing is posed after a stop and its rest, and a new run
/// started while one plays is not marked finished by the old one.
@MainActor
final class RobotPlayerTests: XCTestCase {
    private func run(_ seconds: Double, step: Double = 0.02) -> RobotRun {
        var r = RobotRun()
        r.frames = stride(from: 0.0, through: seconds, by: step).map { RobotRun.Frame(time: $0, values: ["shoulder": $0]) }
        return r
    }

    func testNoPoseLandsAfterStopAndRest() async {
        var log: [String] = []
        // A pose takes a while, as the engine's does, and cannot be cut short: longer than a
        // frame, so a stop always lands while one is under way.
        let player = RobotPlayer(pose: { frame in
            await withCheckedContinuation { done in DispatchQueue.main.asyncAfter(deadline: .now() + 0.03) { done.resume() } }
            log.append("pose \(frame.time)")
        }, rest: { log.append("rest") })
        let long = run(1.0)
        player.play { long }
        try? await Task.sleep(for: .milliseconds(150))
        await player.stop(rest: true).value
        let atRest = log.count
        try? await Task.sleep(for: .milliseconds(200))
        XCTAssertEqual(log.last, "rest")
        XCTAssertEqual(log.count, atRest, "posed after the rest: \(log.suffix(3))")
        XCTAssertTrue(log.dropLast().contains { $0.hasPrefix("pose") }, "it played before the stop")
        XCTAssertFalse(player.running)
        XCTAssertNil(player.run)
    }

    func testANewRunIsNotEndedByTheOldOne() async {
        let player = RobotPlayer(pose: { _ in }, rest: {})
        let first = run(1.0), second = run(0.6)
        player.play { first }
        try? await Task.sleep(for: .milliseconds(80))
        player.play { second }
        try? await Task.sleep(for: .milliseconds(200))
        XCTAssertTrue(player.running, "the old run's end marked the new one finished")
        try? await Task.sleep(for: .milliseconds(700))
        XCTAssertFalse(player.running)
        XCTAssertEqual(player.time ?? 0, 0.6, accuracy: 0.021)
    }

    func testAFailedSimulationSaysSoAndStops() async {
        var failed = false
        let player = RobotPlayer(pose: { _ in }, rest: {})
        player.play({ nil }, failed: { failed = true })
        try? await Task.sleep(for: .milliseconds(50))
        XCTAssertTrue(failed)
        XCTAssertFalse(player.running)
    }
}

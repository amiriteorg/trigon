import XCTest

/// A turntable clip may explode the design as it turns: out over the first half, back over the
/// second, eased at each end, so the clip loops.
final class ClipExplodeTests: XCTestCase {
    func testTheExplosionGoesOutAndBack() {
        let c = Clip(frames: 9, fps: 24, turn: 360)
        XCTAssertEqual(c.explode(at: 0), 0, accuracy: 1e-12, "assembled at the start")
        XCTAssertEqual(c.explode(at: 4), 1, accuracy: 1e-12, "fully out half way")
        XCTAssertEqual(c.explode(at: 8), 0, accuracy: 1e-12, "back at the end")
        XCTAssertEqual(c.explode(at: 2), 0.5, accuracy: 1e-12, "half out a quarter in (eased, symmetric)")
        XCTAssertLessThan(c.explode(at: 1), 0.25, "eased: slow away from assembled")
        XCTAssertEqual(c.explode(at: 3), 1 - c.explode(at: 1), accuracy: 1e-12)
        XCTAssertEqual(Clip(frames: 1, fps: 24, turn: 360).explode(at: 0), 0)
    }
}

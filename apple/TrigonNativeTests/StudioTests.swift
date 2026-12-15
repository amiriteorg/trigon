import XCTest
import simd

/// The viewport's studio lights the model as the path tracer does: the same map, turned the
/// same way, at the same exposure.
final class StudioTests: XCTestCase {
    func testTheSceneSettingsBecomeTheStudios() {
        var scene = LookScene()
        scene.preset = "sunset"
        scene.intensity = 1.5
        scene.rotation = 90
        scene.exposure = 1
        scene.background = "environment"
        let s = Studio(scene)
        XCTAssertEqual(s.preset, "sunset")
        XCTAssertEqual(s.intensity, 1.5, accuracy: 1e-6)
        XCTAssertEqual(s.exposureScale, 2, accuracy: 1e-6, "one stop up doubles")
        XCTAssertEqual(s.background, .environment)
        XCTAssertEqual(Studio(LookScene()).background, .color(LookScene().backgroundColor))
        var clear = LookScene(); clear.background = "transparent"
        XCTAssertEqual(Studio(clear).background, .checker)
    }

    /// Where a direction reads the map, as `Environment::pixel_of` does after the path
    /// tracer's Rz(-rotation): straight up is the top row; turned 90°, +Y reads what +X did.
    func testADirectionReadsTheMapAsThePathTracerDoes() {
        let up = Studio.mapUV(SIMD3(0, 0, 1), rotation: 0)
        XCTAssertEqual(up.y, 0, accuracy: 1e-6)
        let down = Studio.mapUV(SIMD3(0, 0, -1), rotation: 0)
        XCTAssertEqual(down.y, 1, accuracy: 1e-6)
        let x = Studio.mapUV(SIMD3(1, 0, 0), rotation: 0)
        XCTAssertEqual(x.x, 0, accuracy: 1e-6)
        XCTAssertEqual(x.y, 0.5, accuracy: 1e-6)
        let y = Studio.mapUV(SIMD3(0, 1, 0), rotation: 0)
        XCTAssertEqual(y.x, 0.25, accuracy: 1e-6)
        let turned = Studio.mapUV(SIMD3(0, 1, 0), rotation: .pi / 2)
        XCTAssertEqual(turned.x, x.x, accuracy: 1e-6, "turned a quarter, +Y reads what +X did")
    }

    /// A slider's value shown at once while it is dragged: the scene as it would be with that
    /// one value changed, by the key the engine is sent; an unknown key changes nothing.
    func testADraggedSliderChangesTheSceneShown() {
        let scene = LookScene()
        XCTAssertEqual(scene.with("intensity", 2.5).intensity, 2.5)
        XCTAssertEqual(scene.with("rotation_deg", 45).rotation, 45)
        XCTAssertEqual(scene.with("exposure_ev", -1).exposure, -1)
        XCTAssertEqual(scene.with("nonsense", 9), scene)
        XCTAssertEqual(Studio(scene.with("exposure_ev", 1)).exposureScale, 2, accuracy: 1e-9)
    }

    /// The ground shadow follows the scene's switch: on when the engine says nothing (a scene
    /// from before the switch), off when it says off.
    func testTheGroundShadowFollowsTheScenesSwitch() {
        XCTAssertTrue(Studio(Looks(json: ["scene": ["preset": "studio"]]).scene).groundShadow)
        let off = Looks(json: ["scene": ["preset": "studio", "ground_shadow": false]]).scene
        XCTAssertFalse(off.groundShadow)
        XCTAssertFalse(Studio(off).groundShadow)
    }
}

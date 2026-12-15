import XCTest
import SwiftUI

/// Trigon in dark, light, or as the system is: the setting picks the colour scheme, dark when
/// nothing (or nothing known) was chosen, as Trigon has always been.
final class AppearanceTests: XCTestCase {
    func testTheSettingPicksTheScheme() {
        XCTAssertEqual(TrigonAppearance.dark.scheme, .dark)
        XCTAssertEqual(TrigonAppearance.light.scheme, .light)
        XCTAssertNil(TrigonAppearance.system.scheme, "the system's own")
        XCTAssertEqual(TrigonAppearance(rawValue: "nonsense") ?? .dark, .dark)
        XCTAssertEqual(TrigonAppearance.allCases.map(\.title), ["Dark", "Light", "System"])
    }

    /// In the light appearance the 3D view's lines flip: white ink dark, the dark grid a soft
    /// grey on the pale ground; colours (construction orange, axis arrows) and alpha stay.
    func testLinesFlipForALightView() {
        let white = ViewInk.line(SIMD4<Float>(1, 1, 1, 0.9), light: true)
        XCTAssertLessThan(white.x, 0.1)
        XCTAssertEqual(white.w, 0.9)
        let grid = ViewInk.line(SIMD4<Float>(0.205, 0.205, 0.225, 1), light: true)
        XCTAssertGreaterThan(grid.x, 0.75)
        XCTAssertLessThan(grid.x, 0.9)
        let orange = SIMD4<Float>(0.95, 0.62, 0.25, 1)
        XCTAssertEqual(ViewInk.line(orange, light: true), orange)
        XCTAssertEqual(ViewInk.line(SIMD4<Float>(1, 1, 1, 1), light: false), SIMD4<Float>(1, 1, 1, 1), "dark: as drawn")
    }
}

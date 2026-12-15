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
}

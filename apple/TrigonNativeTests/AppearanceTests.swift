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

/// Enforces Trigon's written design system (`Theme` in `Commands.swift`, `docs/design-system.md`):
/// verifies token monotonicity and fails on any raw font size, corner radius, spacing, padding,
/// chrome colour, or animation curve in `apple/TrigonNative/App/` outside `Theme`.
final class DesignSystemTests: XCTestCase {
    func testThemeScalesAreOrderedAndPositive() {
        let sizes = Theme.TypeScale.allCases.map(\.rawValue)
        XCTAssertEqual(sizes, sizes.sorted())
        XCTAssertGreaterThan(sizes.first ?? 0, 0)

        let spaces = [Theme.Space.none, Theme.Space.xxs, Theme.Space.xs, Theme.Space.sm, Theme.Space.md,
                      Theme.Space.lg, Theme.Space.xl, Theme.Space.panel, Theme.Space.xxl]
        XCTAssertEqual(spaces, spaces.sorted())
        XCTAssertEqual(spaces.first, 0)

        let radii = [Theme.Radius.field, Theme.Radius.chip, Theme.Radius.control, Theme.Radius.pane, Theme.Radius.pill]
        XCTAssertEqual(radii, radii.sorted())
        XCTAssertGreaterThan(radii.first ?? 0, 0)
        XCTAssertEqual(Theme.paneRadius, Theme.Radius.pane)
        XCTAssertEqual(Theme.controlRadius, Theme.Radius.control)
        XCTAssertEqual(Theme.chipRadius, Theme.Radius.chip)
        XCTAssertEqual(Theme.panelWidth, Theme.Layout.panelWidth)
        XCTAssertEqual(Theme.browserWidth, Theme.Layout.browserWidth)
    }

    func testNoRawDesignSizesOrStylesOutsideTheme() throws {
        let testsDir = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
        let appDir = testsDir.deletingLastPathComponent().appendingPathComponent("TrigonNative/App", isDirectory: true)
        let files = try FileManager.default.contentsOfDirectory(at: appDir, includingPropertiesForKeys: nil)
            .filter { $0.pathExtension == "swift" }
            .sorted { $0.lastPathComponent < $1.lastPathComponent }
        XCTAssertGreaterThanOrEqual(files.count, 10, "expected SwiftUI app views under \(appDir.path)")

        let rules: [(name: String, regex: NSRegularExpression)] = try [
            ("raw font size", #"\.system\(\s*size:"#.regex()),
            ("raw system text style", #"(?<!Theme)\.font\(\s*\.(callout|caption|caption2|headline|subheadline|footnote|body|title|title2|title3|largeTitle)\b"#.regex()),
            ("raw corner radius", #"cornerRadius:\s*[0-9]"#.regex()),
            ("raw glassPane radius", #"\bglassPane\(\s*[0-9]"#.regex()),
            ("raw spacing", #"\bspacing:\s*[0-9]"#.regex()),
            ("raw padding", #"\.padding\(\s*(?:[^()]*?[,?:]\s*)?-?[0-9]"#.regex()),
            ("raw animation curve", #"(?:\.animation|withAnimation)\([^)\n]*(?<![A-Za-z0-9_])\.(?:spring|easeIn|easeOut|easeInOut|linear|interactiveSpring|bouncy|smooth|snappy)\b"#.regex()),
            ("raw chrome foreground colour", #"foregroundStyle\(\s*\.(?:secondary|primary|white|black|red|blue|green|orange|yellow|gray)\b"#.regex()),
        ]

        var violations: [String] = []
        for file in files {
            let source = try String(contentsOf: file, encoding: .utf8)
            var inDesignSystem = false
            for (index, rawLine) in source.components(separatedBy: .newlines).enumerated() {
                let lineNo = index + 1
                if file.lastPathComponent == "Commands.swift" {
                    if rawLine.contains("// MARK: Design System") { inDesignSystem = true; continue }
                    if rawLine.contains("// MARK: - End Design System") { inDesignSystem = false; continue }
                    if inDesignSystem { continue }
                }
                let code = rawLine.components(separatedBy: "//").first ?? rawLine
                let range = NSRange(code.startIndex..<code.endIndex, in: code)
                for rule in rules where rule.regex.firstMatch(in: code, range: range) != nil {
                    violations.append("\(file.lastPathComponent):\(lineNo): \(rule.name) -> \(code.trimmingCharacters(in: .whitespaces))")
                }
            }
        }
        XCTAssertTrue(
            violations.isEmpty,
            "Found \(violations.count) raw size/style violation(s) outside Theme:\n" + violations.prefix(25).joined(separator: "\n")
        )
    }

    func testEveryRightHandPanelUsesUnifiedPanelPaneAnatomy() throws {
        let testsDir = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
        let appDir = testsDir.deletingLastPathComponent().appendingPathComponent("TrigonNative/App", isDirectory: true)
        let files = try FileManager.default.contentsOfDirectory(at: appDir, includingPropertiesForKeys: nil)
            .filter { $0.pathExtension == "swift" }
            .sorted { $0.lastPathComponent < $1.lastPathComponent }

        let decl = try #"^\s*struct\s+((?:[A-Za-z0-9_]+Panel|FeatureInspector))\s*:\s*View\b"#.regex()
        var found: [String] = []
        var missingPane: [String] = []
        var missingSection: [String] = []

        for file in files {
            let lines = try String(contentsOf: file, encoding: .utf8).components(separatedBy: .newlines)
            var i = 0
            while i < lines.count {
                let line = lines[i]
                let range = NSRange(line.startIndex..<line.endIndex, in: line)
                if let m = decl.firstMatch(in: line, range: range), let r = Range(m.range(at: 1), in: line) {
                    let name = String(line[r])
                    // BrowserPanel is the docked left-hand document tree, not a right-hand inspector/dialog.
                    if name != "BrowserPanel" {
                        // Collect the struct body up to its matching closing brace.
                        var depth = 0
                        var started = false
                        var bodyLines: [String] = []
                        var j = i
                        while j < lines.count {
                            let l = lines[j]
                            bodyLines.append(l)
                            for ch in l {
                                if ch == "{" { depth += 1; started = true }
                                else if ch == "}" { depth -= 1 }
                            }
                            if started && depth == 0 { break }
                            j += 1
                        }
                        let body = bodyLines.joined(separator: "\n")
                        found.append(name)
                        if !body.contains("PanelPane(") {
                            missingPane.append("\(file.lastPathComponent): \(name)")
                        }
                        if !body.contains("PanelSection(") {
                            missingSection.append("\(file.lastPathComponent): \(name)")
                        }
                    }
                }
                i += 1
            }
        }
        XCTAssertGreaterThanOrEqual(found.count, 14, "expected at least 14 right-hand panels/dialogs, found \(found)")
        XCTAssertTrue(missingPane.isEmpty, "Panels missing PanelPane: \(missingPane)")
        XCTAssertTrue(missingSection.isEmpty, "Panels missing PanelSection: \(missingSection)")
    }

    func testMotionTokensHonourReduceMotionAndNoViewBypassesTrigonAnimation() throws {
        XCTAssertLessThan(Theme.Motion.pressScale(pressed: true, reduceMotion: false), 1.0)
        XCTAssertEqual(Theme.Motion.pressScale(pressed: true, reduceMotion: true), 1.0)
        XCTAssertEqual(Theme.Motion.pressScale(pressed: false, reduceMotion: false), 1.0)

        let testsDir = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
        let appDir = testsDir.deletingLastPathComponent().appendingPathComponent("TrigonNative/App", isDirectory: true)
        let files = try FileManager.default.contentsOfDirectory(at: appDir, includingPropertiesForKeys: nil)
            .filter { $0.pathExtension == "swift" }
            .sorted { $0.lastPathComponent < $1.lastPathComponent }

        let rawAnim = try #"\.animation\("#.regex()
        let rawWith = try #"withAnimation\((?!Theme\.Motion\.resolve\()"#.regex()
        var violations: [String] = []
        for file in files {
            let source = try String(contentsOf: file, encoding: .utf8)
            var inDesignSystem = false
            for (index, rawLine) in source.components(separatedBy: .newlines).enumerated() {
                let lineNo = index + 1
                if file.lastPathComponent == "Commands.swift" {
                    if rawLine.contains("// MARK: Design System") { inDesignSystem = true; continue }
                    if rawLine.contains("// MARK: - End Design System") { inDesignSystem = false; continue }
                    if inDesignSystem { continue }
                }
                let code = rawLine.components(separatedBy: "//").first ?? rawLine
                let range = NSRange(code.startIndex..<code.endIndex, in: code)
                if rawAnim.firstMatch(in: code, range: range) != nil {
                    violations.append("\(file.lastPathComponent):\(lineNo): use .trigonAnimation(...) instead of raw .animation(...) -> \(code.trimmingCharacters(in: .whitespaces))")
                }
                if rawWith.firstMatch(in: code, range: range) != nil {
                    violations.append("\(file.lastPathComponent):\(lineNo): use withAnimation(Theme.Motion.resolve(...)) -> \(code.trimmingCharacters(in: .whitespaces))")
                }
            }
        }
        XCTAssertTrue(violations.isEmpty, "Animations bypassing Reduce Motion:\n" + violations.joined(separator: "\n"))
    }

    func testEmptyStatesGuideNextStep() {
        XCTAssertFalse(EmptyState.emptyDesignTitle.isEmpty)
        XCTAssertTrue(EmptyState.emptyDesignDetail.lowercased().contains("sketch"))
        XCTAssertTrue(EmptyState.emptyHistory.lowercased().contains("sketch"))
        XCTAssertTrue(EmptyState.emptyDrawingDetail.lowercased().contains("design"))

        let none = EmptyState.noSearchResults(query: "  xyz  ", tab: "Solid", otherTabs: [])
        XCTAssertTrue(none.contains("“xyz”"))
        XCTAssertTrue(none.lowercased().contains("clear"))

        let elsewhere = EmptyState.noSearchResults(query: "flange", tab: "Solid", otherTabs: ["Sheet Metal"])
        XCTAssertTrue(elsewhere.contains("Solid"))
        XCTAssertTrue(elsewhere.contains("Sheet Metal"))
    }

    func testCommandIconsUseOneFamilyCanonicalStrokesOpticalSizeAndBothAppearances() throws {
        let testsDir = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
        let nativeDir = testsDir.deletingLastPathComponent().appendingPathComponent("TrigonNative", isDirectory: true)
        let appDir = nativeDir.appendingPathComponent("App", isDirectory: true)
        let iconsDir = appDir.appendingPathComponent("Assets.xcassets/Icons", isDirectory: true)

        let fm = FileManager.default
        let assetDirs = try fm.contentsOfDirectory(at: iconsDir, includingPropertiesForKeys: nil)
            .filter { $0.pathExtension == "imageset" && $0.lastPathComponent.hasPrefix("tg_") }
            .sorted { $0.lastPathComponent < $1.lastPathComponent }
        XCTAssertGreaterThanOrEqual(assetDirs.count, 160, "expected full Trigon icon catalogue")

        let assetNames = Set(assetDirs.map { $0.deletingPathExtension().lastPathComponent })
        let canonicalWeights: Set<String> = ["0", "2.6", "4.4", "7.6"]
        let strokeRegex = try #"stroke-width="([^"]+)""#.regex()
        let tgRefRegex = try #""(tg_[a-z0-9_]+)""#.regex()
        let rawIconSize = try #"SCIcon\([^)]*size:\s*\d"#.regex()
        let mixedBarIcon = try #"BarTile\([^)]*\.symbol\("#.regex()

        var missingAssets: [String] = []
        var swiftViolations: [String] = []
        for subdir in ["App", "Viewport"] {
            let dir = nativeDir.appendingPathComponent(subdir, isDirectory: true)
            let files = try fm.contentsOfDirectory(at: dir, includingPropertiesForKeys: nil)
                .filter { $0.pathExtension == "swift" }
                .sorted { $0.lastPathComponent < $1.lastPathComponent }
            for file in files {
                let source = try String(contentsOf: file, encoding: .utf8)
                let fullRange = NSRange(source.startIndex..<source.endIndex, in: source)
                for match in tgRefRegex.matches(in: source, range: fullRange) {
                    if let r = Range(match.range(at: 1), in: source) {
                        let name = String(source[r])
                        if !assetNames.contains(name) {
                            missingAssets.append("\(file.lastPathComponent): \(name)")
                        }
                    }
                }
                if subdir == "App" {
                    for (idx, line) in source.components(separatedBy: .newlines).enumerated() {
                        let code = line.components(separatedBy: "//").first ?? line
                        let r = NSRange(code.startIndex..<code.endIndex, in: code)
                        if rawIconSize.firstMatch(in: code, range: r) != nil {
                            swiftViolations.append("\(file.lastPathComponent):\(idx + 1): raw SCIcon size (use Theme.Icon.*)")
                        }
                        if mixedBarIcon.firstMatch(in: code, range: r) != nil {
                            swiftViolations.append("\(file.lastPathComponent):\(idx + 1): BarTile must use tg_* family, not .symbol(...)")
                        }
                    }
                }
            }
        }
        XCTAssertTrue(missingAssets.isEmpty, "Missing tg_* assets: \(missingAssets)")
        XCTAssertTrue(swiftViolations.isEmpty, "Swift icon discipline violations:\n" + swiftViolations.joined(separator: "\n"))

        var svgViolations: [String] = []
        for dir in assetDirs {
            let iconName = dir.deletingPathExtension().lastPathComponent
            let base = String(iconName.dropFirst(3))
            let contentsURL = dir.appendingPathComponent("Contents.json")
            let contents = try String(contentsOf: contentsURL, encoding: .utf8)
            if !contents.contains("\(base)_light.svg") || !contents.contains("\"dark\"") {
                svgViolations.append("\(iconName): Contents.json must declare both light and dark SVG variants")
            }
            for filename in ["\(base).svg", "\(base)_light.svg"] {
                let svgURL = dir.appendingPathComponent(filename)
                guard fm.fileExists(atPath: svgURL.path) else {
                    svgViolations.append("\(iconName): missing \(filename)")
                    continue
                }
                let svg = try String(contentsOf: svgURL, encoding: .utf8)
                if !svg.contains(#"viewBox="0 0 64 64""#) {
                    svgViolations.append("\(iconName)/\(filename): missing 64×64 viewBox")
                }
                let range = NSRange(svg.startIndex..<svg.endIndex, in: svg)
                for m in strokeRegex.matches(in: svg, range: range) {
                    if let wr = Range(m.range(at: 1), in: svg) {
                        let w = String(svg[wr])
                        if !canonicalWeights.contains(w) {
                            svgViolations.append("\(iconName)/\(filename): non-canonical stroke-width=\(w)")
                        }
                    }
                }
            }
        }
        XCTAssertTrue(svgViolations.isEmpty, "SVG icon violations:\n" + svgViolations.prefix(20).joined(separator: "\n"))
    }
}

private extension String {
    func regex() throws -> NSRegularExpression {
        try NSRegularExpression(pattern: self)
    }
}

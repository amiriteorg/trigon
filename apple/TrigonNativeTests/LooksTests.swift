import CoreGraphics
import ImageIO
import UniformTypeIdentifiers
import XCTest
import simd

final class LooksTests: XCTestCase {
    private let json: [String: Any] = [
        "materials": [["id": "gold", "name": "Gold", "color": [1.0, 0.8, 0.3], "metallic": 1.0, "roughness": 0.2],
                      ["id": "glass-clear", "name": "Glass", "color": [0.9, 0.9, 0.9], "metallic": 0.0, "roughness": 0.05]],
        "assignments": ["Block": "gold"],
        "face_assignments": [["body": "Block", "face": 2, "material": "glass-clear"]],
    ]

    /// A face's own material is read, resolved for drawing, and each change to it undone.
    func testFaceMaterials() throws {
        let looks = Looks(json: json)
        XCTAssertEqual(looks.faceMaterials["Block"]?[2], "glass-clear")
        let drawn = looks.faceLooks(for: "Block")
        XCTAssertEqual(drawn.map(\.face), [2]); XCTAssertEqual(drawn.first?.roughness ?? 0, 0.05, accuracy: 1e-6)
        XCTAssertTrue(looks.faceLooks(for: "Other").isEmpty)

        // Over a face with its own: back to that; over a bare face: cleared.
        let back = try XCTUnwrap(looks.inverse(of: ["assign": ["body": "Block", "face": 2, "material": "gold"]]))
        XCTAssertEqual((back["assign"] as? [String: Any])?["material"] as? String, "glass-clear")
        XCTAssertEqual((back["assign"] as? [String: Any])?["face"] as? Int, 2)
        let clear = try XCTUnwrap(looks.inverse(of: ["assign": ["body": "Block", "face": 4, "material": "gold"]]))
        XCTAssertEqual((clear["unassign"] as? [String: Any])?["face"] as? Int, 4)
        let restore = try XCTUnwrap(looks.inverse(of: ["unassign": ["body": "Block", "face": 2]]))
        XCTAssertEqual((restore["assign"] as? [String: Any])?["material"] as? String, "glass-clear")
        // The body's own stays as it was.
        XCTAssertEqual((looks.inverse(of: ["assign": ["body": "Block", "material": "glass-clear"]])?["assign"] as? [String: Any])?["material"] as? String, "gold")
    }

    /// The scene drawn: a face's triangles found by their face, and its look laid on its body.
    func testFaceLooksDressTheScene() {
        let body = SceneBody(id: 0, name: "Block", positions: [], normals: [], indices: [0, 1, 2, 2, 3, 0, 4, 5, 6],
                             triFace: [1, 1, 2], edgePoints: [], edgeIDs: [], color: .one, metallic: 0, roughness: 0.5)
        XCTAssertEqual(body.indices(ofFace: 1), [0, 1, 2, 2, 3, 0])
        XCTAssertEqual(body.indices(ofFace: 2), [4, 5, 6])
        XCTAssertEqual(body.indices(ofFace: 9), [])
        let scene = SceneSnapshot(revision: 1, bodies: [body])
        let dressed = scene.dressed { name in name == "Block" ? [FaceLook(face: 2, color: SIMD3(1, 0, 0), metallic: 1, roughness: 0.1)] : [] }
        XCTAssertEqual(dressed.bodies.first?.faceLooks.map(\.face), [2])
    }
}

/// A scene's render camera and lens: read from the engine, undone to what they were, and a
/// camera saved from the view put back in the viewport looking the same way.
final class RenderCameraTests: XCTestCase {
    func testTheSceneReadsAndUndoesItsCameraAndLens() throws {
        let json: [String: Any] = ["scene": ["camera": ["eye": [100.0, -50.0, 40.0], "target": [0.0, 0.0, 5.0], "up": [0.0, 0.0, 1.0], "fov": 0.5],
                                             "depth_of_field": ["f_stop": 2.8, "focus_mm": 120.0]]]
        let looks = Looks(json: json)
        let cam = try XCTUnwrap(looks.scene.camera)
        XCTAssertEqual(cam.eye, SIMD3(100, -50, 40)); XCTAssertEqual(cam.fov, 0.5)
        XCTAssertEqual(looks.scene.fStop, 2.8); XCTAssertEqual(looks.scene.focus, 120)
        let back = try XCTUnwrap(looks.inverse(of: ["scene": ["camera": NSNull(), "depth_of_field": NSNull()]])?["scene"] as? [String: Any])
        XCTAssertEqual((back["camera"] as? [String: Any])?["fov"] as? Double, 0.5)
        XCTAssertEqual((back["depth_of_field"] as? [String: Any])?["f_stop"] as? Double, 2.8)
        let none = try XCTUnwrap(Looks().inverse(of: ["scene": ["camera": cam.json]])?["scene"] as? [String: Any])
        XCTAssertTrue(none["camera"] is NSNull, "undoing the first camera clears it")
    }

    func testALensIsItsFocalLength() {
        XCTAssertEqual(RenderCamera.focalLength(fov: RenderCamera.fov(focalLength: 50)), 50, accuracy: 1e-9)
        XCTAssertEqual(RenderCamera.fov(focalLength: 50) * 180 / .pi, 26.99, accuracy: 0.01, "a 50 mm lens sees 27° up and down")
    }

    func testASavedCameraLooksTheSameWayInTheViewport() {
        let eye = SIMD3<Double>(80, -60, 50), target = SIMD3<Double>(1, 2, 3)
        let cam = Camera.looking(from: eye, at: target, up: SIMD3(0, 0, 1), fov: 0.4)
        XCTAssertEqual(simd_length(cam.eye - eye), 0, accuracy: 1e-9)
        XCTAssertEqual(simd_dot(-cam.back, simd_normalize(target - eye)), 1, accuracy: 1e-9)
        XCTAssertEqual(simd_dot(cam.right, SIMD3(0, 0, 1)), 0, accuracy: 1e-9, "level: its right runs flat")
        XCTAssertGreaterThan(cam.upward.z, 0, "and its up is up")
        XCTAssertEqual(cam.fov, 0.4)
        // A degenerate up along the Y view axis still yields a finite, unit-length orientation.
        let alongY = Camera.looking(from: SIMD3(0, 50, 0), at: .zero, up: SIMD3(0, 1, 0), fov: 0.5)
        XCTAssertEqual(simd_length(alongY.right), 1, accuracy: 1e-9)
        XCTAssertEqual(simd_length(alongY.upward), 1, accuracy: 1e-9)
    }

    func testGroundShadowUndoes() throws {
        let looks = Looks(json: ["scene": ["ground_shadow": true]])
        let back = try XCTUnwrap(looks.inverse(of: ["scene": ["ground_shadow": false]])?["scene"] as? [String: Any])
        XCTAssertEqual(back["ground_shadow"] as? Bool, true)
    }

    func testShadowProjectionMapsCastShadowBehindOccluderAndRotates() {
        let lo = SIMD3<Double>(-10, -10, 0), hi = SIMD3<Double>(10, 10, 40)
        let envDir = simd_normalize(SIMD3<Double>(1, -1, 0.8))
        let light0 = ShadowProjection.worldLight(envDirection: envDir, rotation: 0)
        let proj = ShadowProjection.build(min: lo, max: hi, lightDir: light0)
        // Top corner (10, -10, 40) casts a shadow onto z = 0 along -light0.
        let top = SIMD3<Double>(10, -10, 40)
        let t = (top.z - lo.z) / light0.z
        let ground = SIMD3<Double>(top.x - light0.x * t, top.y - light0.y * t, lo.z)
        let pTop = proj.lightViewProj * SIMD4<Float>(Float(top.x), Float(top.y), Float(top.z), 1)
        let pGround = proj.lightViewProj * SIMD4<Float>(Float(ground.x), Float(ground.y), Float(ground.z), 1)
        XCTAssertEqual(pTop.x, pGround.x, accuracy: 1e-4, "shadow lands on the exact same light-space X")
        XCTAssertEqual(pTop.y, pGround.y, accuracy: 1e-4, "shadow lands on the exact same light-space Y")
        XCTAssertGreaterThan(pGround.z, pTop.z + 0.05, "ground is strictly further from the light than the top corner")
        XCTAssertTrue(pGround.x > -1 && pGround.x < 1 && pGround.y > -1 && pGround.y < 1 && pGround.z > 0 && pGround.z < 1)
        XCTAssertTrue(Float(ground.x) >= proj.quadMin.x && Float(ground.x) <= proj.quadMax.x)
        XCTAssertTrue(Float(ground.y) >= proj.quadMin.y && Float(ground.y) <= proj.quadMax.y)
        // Rotating the environment by 180 degrees flips the light's XY direction.
        let light180 = ShadowProjection.worldLight(envDirection: envDir, rotation: .pi)
        XCTAssertEqual(light180.x, -light0.x, accuracy: 1e-9)
        XCTAssertEqual(light180.y, -light0.y, accuracy: 1e-9)
        XCTAssertEqual(light180.z, light0.z, accuracy: 1e-9)
    }

    func testFaceLooksPreserveOpticalPropertiesAndMultiscatterConservesEnergy() throws {
        let json: [String: Any] = [
            "materials": [
                ["id": "glass-clear", "name": "Glass, clear", "color": [1.0, 1.0, 1.0],
                 "metallic": 0.0, "roughness": 0.0, "ior": 1.52, "transmission": 1.0,
                 "clearcoat": 0.0, "clearcoat_roughness": 0.03, "emission": [0.0, 0.0, 0.0]],
                ["id": "paint-red-car", "name": "Car paint, red", "color": [0.5, 0.02, 0.02],
                 "metallic": 0.0, "roughness": 0.4, "ior": 1.5, "transmission": 0.0,
                 "clearcoat": 1.0, "clearcoat_roughness": 0.02, "emission": [0.0, 0.0, 0.0]],
            ],
            "face_assignments": [
                ["body": "Body1", "face": 0, "material": "glass-clear"],
                ["body": "Body1", "face": 1, "material": "paint-red-car"],
            ],
        ]
        let looks = Looks(json: json)
        let faces = looks.faceLooks(for: "Body1")
        XCTAssertEqual(faces.count, 2)
        XCTAssertEqual(faces[0].transmission, 1.0, accuracy: 1e-5)
        XCTAssertEqual(faces[0].ior, 1.52, accuracy: 1e-5)
        XCTAssertEqual(faces[1].clearcoat, 1.0, accuracy: 1e-5)
        XCTAssertEqual(faces[1].clearcoatRoughness, 0.02, accuracy: 1e-5)

        // Dielectric F0 for glass (IOR 1.52) is ~0.0426; polycarbonate (1.585) is higher (~0.0512).
        XCTAssertEqual(MaterialOptics.dielectricF0(ior: 1.52), 0.04258, accuracy: 1e-4)
        XCTAssertGreaterThan(MaterialOptics.dielectricF0(ior: 1.585), MaterialOptics.dielectricF0(ior: 1.5))

        // White furnace: multiscatter rough metal (albedo = 1, single-scatter Ess = 0.72) still
        // reflects 100% of unit radiance (no darkening on rough aluminium sides!).
        let metal = MaterialOptics.splitSumWeights(albedo: SIMD3(1, 1, 1), metallic: 1.0, ior: 1.5, brdf: SIMD2(0.65, 0.07))
        XCTAssertEqual(metal.specular.x, 1.0, accuracy: 1e-6)
        XCTAssertEqual(metal.diffuse.x, 0.0, accuracy: 1e-6)

        // White Lambertian dielectric conserves energy too (specular + diffuse = 1).
        let plastic = MaterialOptics.splitSumWeights(albedo: SIMD3(1, 1, 1), metallic: 0.0, ior: 1.5, brdf: SIMD2(0.65, 0.07))
        XCTAssertEqual(plastic.specular.x + plastic.diffuse.x, 1.0, accuracy: 1e-6)
    }

    func testProgressiveScheduleRefinesAndPreservesAspect() throws {
        let draft = ProgressiveSchedule.steps(target: 32)
        XCTAssertEqual(draft.map(\.total), [2, 4, 8, 16, 32])
        XCTAssertEqual(draft.map(\.samples).reduce(0, +), 32)
        XCTAssertEqual(draft.map(\.denoise), [false, false, false, true, true])

        let fine = ProgressiveSchedule.steps(target: 128)
        XCTAssertEqual(fine.last?.total, 128)
        XCTAssertEqual(fine.last?.denoise, true)
        XCTAssertEqual(fine.map(\.samples).reduce(0, +), 128)

        let tiny = ProgressiveSchedule.steps(target: 5)
        XCTAssertEqual(tiny.map(\.total), [2, 4, 5])
        XCTAssertEqual(tiny.last?.denoise, true)

        let sz = try XCTUnwrap(ProgressiveSchedule.viewportSize(points: SIMD2(1032, 1376), scale: 2, maxSide: 1024))
        XCTAssertEqual(sz.height, 1024)
        XCTAssertEqual(Double(sz.width) / Double(sz.height), 1032.0 / 1376.0, accuracy: 0.01)
        XCTAssertNil(ProgressiveSchedule.viewportSize(points: SIMD2(0, 0), scale: 2))
    }

    func testCustomEnvironmentParsingUndoAndRGBEImport() throws {
        // Parse custom_environment metadata and verify Studio maps it to `custom:<id>`.
        let withCustom = Looks(json: [
            "scene": [
                "preset": "studio",
                "custom_environment": ["name": "Warm Loft", "id": "0123456789abcdef"],
            ],
            "presets": ["studio", "sunset"],
        ])
        XCTAssertEqual(withCustom.scene.customEnvironment, CustomEnvironmentInfo(name: "Warm Loft", id: "0123456789abcdef"))
        XCTAssertEqual(Studio(withCustom.scene).preset, "custom:0123456789abcdef")

        // Inverse when switching from custom HDR back to a preset restores the custom HDR by id.
        let backFromPreset = try XCTUnwrap(withCustom.inverse(of: ["scene": ["preset": "sunset"]])?["scene"] as? [String: Any])
        XCTAssertEqual((backFromPreset["custom_environment"] as? [String: Any])?["id"] as? String, "0123456789abcdef")

        // Inverse when importing a custom HDR over a preset restores the preset and clears custom.
        let plain = Looks(json: ["scene": ["preset": "sunset"], "presets": ["studio", "sunset"]])
        XCTAssertEqual(Studio(plain.scene).preset, "sunset")
        let backFromCustom = try XCTUnwrap(plain.inverse(of: ["scene": ["custom_environment": ["path": "/tmp/a.hdr"]]])?["scene"] as? [String: Any])
        XCTAssertTrue(backFromCustom["custom_environment"] is NSNull)
        XCTAssertEqual(backFromCustom["preset"] as? String, "sunset")

        // Display name cleanup and content types include HDR/EXR.
        XCTAssertEqual(HDREnvironmentImport.displayName(for: URL(fileURLWithPath: "/tmp/studio_loft-2k.hdr")), "studio loft 2k")
        XCTAssertGreaterThanOrEqual(HDREnvironmentImport.contentTypes.count, 1)

        // Radiance RGBE encoding preserves HDR radiance > 1.0 (e.g. a bright 12.0 sun).
        let rgbe = HDREnvironmentImport.encodeRGBE(width: 2, height: 1, rgb: [12.0, 6.0, 2.0, 0.0, 0.0, 0.0])
        let header = try XCTUnwrap(String(data: rgbe.prefix(rgbe.count - 8), encoding: .utf8))
        XCTAssertTrue(header.contains("#?RADIANCE"))
        XCTAssertTrue(header.contains("-Y 1 +X 2"))
        let body = [UInt8](rgbe.suffix(8))
        // 12.0 = 0.75 * 2^4 -> exponent = 4 + 128 = 132, R = floor(0.75 * 256) = 192.
        XCTAssertEqual(body[3], 132)
        XCTAssertEqual(body[0], 192)
        XCTAssertEqual(body[4...7], [0, 0, 0, 0])

        // OpenEXR import via ImageIO preserves linear HDR values > 1.0 without clamping to 1.0.
        if let exrType = UTType(filenameExtension: "exr"),
           let space = CGColorSpace(name: CGColorSpace.extendedLinearSRGB) {
            let tmp = FileManager.default.temporaryDirectory.appendingPathComponent("trigon-exr-\(UUID().uuidString)")
            defer { try? FileManager.default.removeItem(at: tmp) }
            try FileManager.default.createDirectory(at: tmp, withIntermediateDirectories: true)
            let exrURL = tmp.appendingPathComponent("sun_studio.exr")
            var floats: [Float] = [12.0, 6.0, 2.0, 1.0,  0.5, 0.5, 0.5, 1.0]
            let bitmapInfo = CGBitmapInfo.floatComponents.rawValue | CGBitmapInfo.byteOrder32Little.rawValue | CGImageAlphaInfo.premultipliedLast.rawValue
            let cg = try XCTUnwrap(floats.withUnsafeMutableBytes { buf -> CGImage? in
                guard let ctx = CGContext(data: buf.baseAddress, width: 2, height: 1, bitsPerComponent: 32, bytesPerRow: 32, space: space, bitmapInfo: bitmapInfo) else { return nil }
                return ctx.makeImage()
            })
            if let dest = CGImageDestinationCreateWithURL(exrURL as CFURL, exrType.identifier as CFString, 1, nil) {
                CGImageDestinationAddImage(dest, cg, nil)
                if CGImageDestinationFinalize(dest) {
                    let prepared = try HDREnvironmentImport.prepareHDR(from: exrURL, into: tmp.appendingPathComponent("out"))
                    XCTAssertEqual(prepared.name, "sun studio")
                    let hdr = try Data(contentsOf: prepared.url)
                    let px = [UInt8](hdr.suffix(8))
                    // Exponent >= 131 confirms radiance > 4.0 survived EXR -> ImageIO -> RGBE unclamped.
                    XCTAssertGreaterThanOrEqual(px[3], 131)
                    XCTAssertGreaterThan(px[0], px[2])
                }
            }
        }
    }

    func testProceduralMaterialsParseAndCarryCategoriesAndParameters() throws {
        let looks = Looks(json: [
            "materials": [
                ["id": "wood-oak", "name": "Oak, natural", "color": [0.44, 0.28, 0.14], "metallic": 0.0, "roughness": 0.55,
                 "tex_kind": 3, "tex": [3.6, 0.52, 0.60, 0.35], "category": "wood"],
                ["id": "stone-marble-white", "name": "Marble, Carrara", "color": [0.84, 0.83, 0.81], "metallic": 0.0, "roughness": 0.14,
                 "tex_kind": 4, "tex": [14.0, 0.68, 0.88, 0.10], "category": "stone"],
                ["id": "fabric-denim", "name": "Denim, indigo", "color": [0.07, 0.14, 0.29], "metallic": 0.0, "roughness": 0.84,
                 "tex_kind": 5, "tex": [1.5, 0.58, 0.80, 0.65], "category": "fabric"],
                ["id": "leather-saddle", "name": "Leather, saddle brown", "color": [0.30, 0.12, 0.045], "metallic": 0.0, "roughness": 0.42,
                 "tex_kind": 6, "tex": [2.2, 0.58, 0.75, 0.65], "category": "leather"],
            ],
            "face_assignments": [["body": "Body1", "face": 1, "material": "wood-oak"]],
        ])
        XCTAssertEqual(looks.categories, ["wood", "stone", "fabric", "leather"])
        XCTAssertEqual(LookMaterial.categoryName("wood"), "Wood")
        XCTAssertEqual(LookMaterial.categoryName("stone"), "Stone")
        XCTAssertEqual(LookMaterial.categoryName("fabric"), "Fabric")
        XCTAssertEqual(LookMaterial.categoryName("leather"), "Leather")
        let face = try XCTUnwrap(looks.faceLooks(for: "Body1").first)
        XCTAssertEqual(face.texKind, 3)
        XCTAssertEqual(face.tex.x, 3.6, accuracy: 1e-4)
        XCTAssertEqual(face.tex.w, 0.35, accuracy: 1e-4)
    }

    func testSwatchImageCacheConvertsRGBAAndRoundTripsPNGOnDisk() throws {
        let size = 16
        var rgba = [UInt8](repeating: 0, count: size * size * 4)
        // Center pixel opaque warm oak; corner pixel transparent.
        let mid = (8 * size + 8) * 4
        rgba[mid] = 180; rgba[mid + 1] = 120; rgba[mid + 2] = 60; rgba[mid + 3] = 255
        let img = try XCTUnwrap(SwatchImageCache.cgImage(rgba: Data(rgba), size: size))
        XCTAssertEqual(img.width, size)
        XCTAssertEqual(img.height, size)
        // Wrong length or invalid size is rejected cleanly.
        XCTAssertNil(SwatchImageCache.cgImage(rgba: Data(repeating: 0, count: 10), size: size))
        XCTAssertNil(SwatchImageCache.cgImage(rgba: Data(rgba), size: 8))

        let tmp = FileManager.default.temporaryDirectory.appendingPathComponent("trigon-swatch-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: tmp) }
        XCTAssertNil(SwatchImageCache.load(id: "wood-oak", directory: tmp))
        SwatchImageCache.save(id: "wood-oak", image: img, directory: tmp)
        let loaded = try XCTUnwrap(SwatchImageCache.load(id: "wood-oak", directory: tmp))
        XCTAssertEqual(loaded.width, size)
        XCTAssertEqual(loaded.height, size)
    }
}

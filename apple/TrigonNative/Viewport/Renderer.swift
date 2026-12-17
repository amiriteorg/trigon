import MetalKit
import Accelerate
import simd

/// Matches `Uniforms` in Shaders.metal.
struct Uniforms {
    var viewProj = matrix_identity_float4x4
    var view = matrix_identity_float4x4
    var eye = SIMD3<Float>()
    var viewport = SIMD2<Float>()
    var edgeWidth: Float = 1.5
    var body: UInt32 = 0
    var selectedCount: UInt32 = 0
    /// 1 when the body carries a result per vertex (buffer 4), drawn as a colour map.
    var hasValues: UInt32 = 0
    var sectioned: UInt32 = 0
    var hoverKind: UInt32 = 0
    var hoverBody: UInt32 = 0
    var hoverIndex: UInt32 = 0
    var color = SIMD3<Float>()
    var metallic: Float = 0
    var roughness: Float = 0.5
    /// The section plane: normal and offset; the side beyond it is cut away.
    var clip = SIMD4<Float>()
    /// The surface analysis drawn: 0 none, 1 zebra, 2 draft.
    var analysis: UInt32 = 0
    var stripes: Float = 12
    /// Draft: the pull direction, and the sine of the draft angle in w.
    var pull = SIMD4<Float>()
    /// 1 in the Render workspace's studio: lit by the environment map (texture 0).
    var studio: UInt32 = 0
    var envIntensity: Float = 1
    /// 2 to the exposure in stops.
    var exposure: Float = 1
    var envLevels: Float = 1
    /// cos and sin of minus the environment's turn about Z.
    var envRot = SIMD2<Float>(1, 0)
    var ior: Float = 1.5
    var transmission: Float = 0
    var clearcoat: Float = 0
    var clearcoatRoughness: Float = 0.03
    /// Linear emitted light (xyz).
    var emission = SIMD4<Float>()
    /// Procedural texture parameters and scene bounds centre (xyz, mm), matching `pathtrace.wgsl`.
    var tex = SIMD4<Float>()
    var sceneOrigin = SIMD4<Float>()
    var texKind: UInt32 = 0
    var texPad0: UInt32 = 0
    var texPad1: UInt32 = 0
    var texPad2: UInt32 = 0
}

private struct PrefilterUniforms {
    var roughness: Float
    var srcWidth: Float
    var srcHeight: Float
    var srcMaxMip: Float
}

private struct BackdropUniforms {
    var inverseViewProj: simd_float4x4
    var eye: SIMD3<Float>
    var kind: UInt32
    var color: SIMD3<Float>
    var envIntensity: Float
    var envRot: SIMD2<Float>
    var exposure: Float
    var envLevels: Float
}

private struct ShadowUniforms {
    var lightViewProj: simd_float4x4
    var clip: SIMD4<Float>
    var sectioned: UInt32
    var pad0: UInt32 = 0
    var pad1: UInt32 = 0
    var pad2: UInt32 = 0
}

private struct GroundUniforms {
    var viewProj: simd_float4x4
    var lightViewProj: simd_float4x4
    var centre: SIMD4<Float>
    var extent: SIMD4<Float>
    var quad: SIMD4<Float>
    var eye: SIMD4<Float>
}

/// Draws the design with Metal. Built for Apple silicon: reverse-Z depth, 4× MSAA resolved in
/// tile memory, and no frame drawn unless something changed (`needsDraw`), so a still view
/// costs nothing.
final class Renderer: NSObject, MTKViewDelegate {
    let device: MTLDevice
    private let queue: MTLCommandQueue
    private let meshPipeline: MTLRenderPipelineState
    private let glassPipeline: MTLRenderPipelineState
    private let edgePipeline: MTLRenderPipelineState
    private let meshPickPipeline: MTLRenderPipelineState
    private let edgePickPipeline: MTLRenderPipelineState
    private let depthState: MTLDepthStencilState
    private let linePipeline: MTLRenderPipelineState
    private let overState: MTLDepthStencilState
    /// The ground grid (on the XY plane, behind the model): minor and major lines.
    var grid: (minor: [Float], major: [Float]) = ([], []) {
        didSet { gridBuffers = [gridLines[0], gridLines[1]].map(lineBuffer) }
    }
    /// The grid's lines on the GPU, made when the grid changes, not at every frame.
    private var gridBuffers: [MTLBuffer?] = []
    private var gridLines: [(points: [Float], color: SIMD4<Float>, width: Float)] {
        [(grid.minor, SIMD4(0.205, 0.205, 0.225, 1), 1), (grid.major, SIMD4(0.27, 0.27, 0.29, 1), 1)]
    }
    private let gridState: MTLDepthStencilState
    /// Lines drawn over the model, each set in its colour and width (points).
    var overlays: [(points: [Float], color: SIMD4<Float>, width: Float)] = []
    /// Lines that bodies hide (finished sketches shown in the Browser), unlike `overlays`.
    var sceneLines: [(points: [Float], color: SIMD4<Float>, width: Float)] = [] {
        didSet { sceneLineBuffers = sceneLines.map(lineBuffer) }
    }
    /// The scene lines' points on the GPU, made when the lines change, not at every frame.
    private var sceneLineBuffers: [MTLBuffer?] = []

    /// A line set's points as a buffer, when too many for `setVertexBytes` (4 KB).
    private func lineBuffer(_ set: (points: [Float], color: SIMD4<Float>, width: Float)) -> MTLBuffer? {
        guard set.points.count * 4 > 4096 else { return nil }
        return device.makeBuffer(bytes: set.points, length: set.points.count * 4, options: .storageModeShared)
    }
    /// A section through the design (normal, offset), or nil for none.
    var section: SIMD4<Float>?
    /// A surface analysis drawn over the materials (zebra, draft), or none.
    var analysis: SurfaceAnalysis?

    private struct GPUBody {
        let vertices: MTLBuffer
        let indices: MTLBuffer
        let indexCount: Int
        let triFace: MTLBuffer
        let edges: MTLBuffer?
        let edgeIDs: MTLBuffer?
        let segments: Int
        let color: SIMD3<Float>
        let metallic: Float
        let roughness: Float
        let ior: Float
        let transmission: Float
        let clearcoat: Float
        let clearcoatRoughness: Float
        let emission: SIMD3<Float>
        let texKind: UInt32
        let tex: SIMD4<Float>
        let values: MTLBuffer?
        /// A shown mode's movement per vertex, while the body swings in it.
        var motion: MTLBuffer?
        /// Faces with their own material: their triangles, drawn again over the body's.
        var faces: [(indices: MTLBuffer, count: Int, look: FaceLook)] = []
    }
    private var bodies: [GPUBody] = []

    /// A canvas or decal on the GPU: its triangles (x, y, z, u, v) and its picture.
    private struct GPUPicture {
        let vertices: MTLBuffer
        let count: Int
        let texture: MTLTexture
        let opacity: Float
    }
    private var pictures: [GPUPicture] = []
    private let picturePipeline: MTLRenderPipelineState
    private let pictureState: MTLDepthStencilState

    private struct PictureUniforms {
        var viewProj: simd_float4x4
        var clip: SIMD4<Float>
        var opacity: Float
        var sectioned: UInt32
    }

    /// The Render workspace's live studio, or nil for the modelling look. Changing the
    /// lighting preset loads its map; the rest applies at the next frame.
    var studio: Studio? {
        didSet {
            if studio?.preset != oldValue?.preset {
                let loaded = studio.flatMap { loadEnvironment($0.preset) }
                environment = loaded?.raw
                prefilteredEnvironment = loaded?.prefiltered
                irradiance = studio.flatMap { loadIrradiance($0.preset) }
                keyLight = studio.flatMap { loadKeyLight($0.preset) }
            }
        }
    }
    /// The studio's lighting environment (raw mipmapped for backdrop, GGX-prefiltered mip chain
    /// for specular IBL), its diffuse irradiance map, 2D GGX BRDF LUT, and dominant key light.
    private var environment: MTLTexture?
    private var prefilteredEnvironment: MTLTexture?
    private var irradiance: MTLTexture?
    private let brdfLut: MTLTexture
    private let prefilterPipeline: MTLComputePipelineState
    private var keyLight: (direction: SIMD3<Double>, concentration: Float, spread: Float)?
    /// Something to bind when there is no environment.
    private let blankEnvironment: MTLTexture
    private let backdropPipeline: MTLRenderPipelineState
    private let groundPipeline: MTLRenderPipelineState
    private let shadowPipeline: MTLRenderPipelineState
    private let shadowDepthState: MTLDepthStencilState
    private let shadowMap: MTLTexture
    /// Where a swinging body is in its swing now (mm along its mode's largest movement).
    private var swing: Float = 0
    /// The model's bounds, for the studio's ground.
    private var bounds: (min: SIMD3<Double>, max: SIMD3<Double>)?

    /// The light appearance's 3D view: a pale ground, lines in ink (see `ViewInk`).
    var lightView = false
    /// When true, draws only the studio backdrop (HDR dome or transparency checker), skipping
    /// Metal's raster bodies and cast shadow while a live path-traced frame is overlaid on top.
    var backdropOnly = false

    var camera = Camera.looking(at: .zero, distance: 300)
    /// Everything highlighted as selected (a dialog's picks, or the one picked).
    var selection: [Pick] = []
    var hover: Pick?
    /// Points per pixel of the drawable.
    var scale: Double = 2
    var onDraw: (() -> Void)?
    var onResize: (() -> Void)?

    init?(view: MTKView) {
        guard let device = view.device ?? MTLCreateSystemDefaultDevice(),
              let queue = device.makeCommandQueue(),
              let library = device.makeDefaultLibrary() else { return nil }
        self.device = device
        self.queue = queue
        view.device = device
        // Display-referred: the shader's numbers are what the screen shows (materials arrive
        // linear and are converted in the shader).
        view.colorPixelFormat = .bgra8Unorm
        view.depthStencilPixelFormat = .depth32Float
        view.sampleCount = 4
        view.clearDepth = 0 // reverse Z
        view.clearColor = MTLClearColor(red: 40.0 / 255, green: 40.0 / 255, blue: 45.0 / 255, alpha: 1)  // graphite #28282D

        let vertexDescriptor = MTLVertexDescriptor()
        vertexDescriptor.attributes[0].format = .float3
        vertexDescriptor.attributes[0].offset = 0
        vertexDescriptor.attributes[0].bufferIndex = 0
        vertexDescriptor.attributes[1].format = .float3
        vertexDescriptor.attributes[1].offset = 12
        vertexDescriptor.attributes[1].bufferIndex = 0
        vertexDescriptor.layouts[0].stride = 24

        func pipeline(_ vertex: String, _ fragment: String, mesh: Bool, pick: Bool) -> MTLRenderPipelineState? {
            let d = MTLRenderPipelineDescriptor()
            d.vertexFunction = library.makeFunction(name: vertex)
            d.fragmentFunction = library.makeFunction(name: fragment)
            if mesh { d.vertexDescriptor = vertexDescriptor }
            d.depthAttachmentPixelFormat = .depth32Float
            if pick {
                d.colorAttachments[0].pixelFormat = .r32Uint
                d.colorAttachments[1].pixelFormat = .r32Float
                d.rasterSampleCount = 1
            } else {
                d.colorAttachments[0].pixelFormat = view.colorPixelFormat
                d.rasterSampleCount = view.sampleCount
            }
            return try? device.makeRenderPipelineState(descriptor: d)
        }
        guard let mesh = pipeline("mesh_vertex", "mesh_fragment", mesh: true, pick: false),
              let edge = pipeline("edge_vertex", "edge_fragment", mesh: false, pick: false),
              let meshPick = pipeline("mesh_vertex", "mesh_pick", mesh: true, pick: true),
              let edgePick = pipeline("edge_pick_vertex", "edge_pick", mesh: false, pick: true),
              let line = pipeline("line_vertex", "line_fragment", mesh: false, pick: false) else { return nil }
        let pictureDescriptor = MTLRenderPipelineDescriptor()
        pictureDescriptor.vertexFunction = library.makeFunction(name: "picture_vertex")
        pictureDescriptor.fragmentFunction = library.makeFunction(name: "picture_fragment")
        pictureDescriptor.depthAttachmentPixelFormat = .depth32Float
        pictureDescriptor.rasterSampleCount = view.sampleCount
        let blend = pictureDescriptor.colorAttachments[0]!
        blend.pixelFormat = view.colorPixelFormat
        blend.isBlendingEnabled = true
        blend.sourceRGBBlendFactor = .sourceAlpha
        blend.destinationRGBBlendFactor = .oneMinusSourceAlpha
        blend.sourceAlphaBlendFactor = .one
        blend.destinationAlphaBlendFactor = .oneMinusSourceAlpha
        let pictureDepth = MTLDepthStencilDescriptor()
        pictureDepth.depthCompareFunction = .greaterEqual
        pictureDepth.isDepthWriteEnabled = false
        guard let picture = try? device.makeRenderPipelineState(descriptor: pictureDescriptor),
              let pictureState = device.makeDepthStencilState(descriptor: pictureDepth) else { return nil }
        // The studio's backdrop (opaque, behind everything) and its ground (a shadow, blended).
        let backdropDescriptor = MTLRenderPipelineDescriptor()
        backdropDescriptor.vertexFunction = library.makeFunction(name: "backdrop_vertex")
        backdropDescriptor.fragmentFunction = library.makeFunction(name: "backdrop_fragment")
        backdropDescriptor.depthAttachmentPixelFormat = .depth32Float
        backdropDescriptor.rasterSampleCount = view.sampleCount
        backdropDescriptor.colorAttachments[0].pixelFormat = view.colorPixelFormat
        let groundDescriptor = MTLRenderPipelineDescriptor()
        groundDescriptor.vertexFunction = library.makeFunction(name: "ground_vertex")
        groundDescriptor.fragmentFunction = library.makeFunction(name: "ground_fragment")
        groundDescriptor.depthAttachmentPixelFormat = .depth32Float
        groundDescriptor.rasterSampleCount = view.sampleCount
        let shade = groundDescriptor.colorAttachments[0]!
        shade.pixelFormat = view.colorPixelFormat
        shade.isBlendingEnabled = true
        shade.sourceRGBBlendFactor = .sourceAlpha
        shade.destinationRGBBlendFactor = .oneMinusSourceAlpha
        shade.sourceAlphaBlendFactor = .zero
        shade.destinationAlphaBlendFactor = .one
        let shadowDescriptor = MTLRenderPipelineDescriptor()
        shadowDescriptor.vertexFunction = library.makeFunction(name: "shadow_vertex")
        shadowDescriptor.fragmentFunction = library.makeFunction(name: "shadow_fragment")
        shadowDescriptor.vertexDescriptor = vertexDescriptor
        shadowDescriptor.depthAttachmentPixelFormat = .depth32Float
        shadowDescriptor.rasterSampleCount = 1
        let shadowDepth = MTLDepthStencilDescriptor()
        shadowDepth.depthCompareFunction = .less
        shadowDepth.isDepthWriteEnabled = true
        let shadowTex = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: .depth32Float, width: 1024, height: 1024, mipmapped: false)
        shadowTex.usage = [.renderTarget, .shaderRead]
        shadowTex.storageMode = .private
        let glassDescriptor = MTLRenderPipelineDescriptor()
        glassDescriptor.vertexFunction = library.makeFunction(name: "mesh_vertex")
        glassDescriptor.fragmentFunction = library.makeFunction(name: "mesh_fragment")
        glassDescriptor.vertexDescriptor = vertexDescriptor
        glassDescriptor.depthAttachmentPixelFormat = .depth32Float
        glassDescriptor.rasterSampleCount = view.sampleCount
        let glassBlend = glassDescriptor.colorAttachments[0]!
        glassBlend.pixelFormat = view.colorPixelFormat
        glassBlend.isBlendingEnabled = true
        glassBlend.sourceRGBBlendFactor = .one
        glassBlend.destinationRGBBlendFactor = .oneMinusSourceAlpha
        glassBlend.sourceAlphaBlendFactor = .one
        glassBlend.destinationAlphaBlendFactor = .oneMinusSourceAlpha

        let lutDesc = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: .rg16Float, width: 128, height: 128, mipmapped: false)
        lutDesc.usage = [.shaderRead, .shaderWrite]
        lutDesc.storageMode = .private

        let blankDescriptor = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: .rgba16Float, width: 1, height: 1, mipmapped: false)
        guard let backdrop = try? device.makeRenderPipelineState(descriptor: backdropDescriptor),
              let ground = try? device.makeRenderPipelineState(descriptor: groundDescriptor),
              let shadowPipe = try? device.makeRenderPipelineState(descriptor: shadowDescriptor),
              let shadowDepthSt = device.makeDepthStencilState(descriptor: shadowDepth),
              let shadowTexObj = device.makeTexture(descriptor: shadowTex),
              let glassPipe = try? device.makeRenderPipelineState(descriptor: glassDescriptor),
              let brdfFn = library.makeFunction(name: "brdf_lut_kernel"),
              let prefilterFn = library.makeFunction(name: "prefilter_env_kernel"),
              let brdfPipe = try? device.makeComputePipelineState(function: brdfFn),
              let prefilterPipe = try? device.makeComputePipelineState(function: prefilterFn),
              let lutTex = device.makeTexture(descriptor: lutDesc),
              let blank = device.makeTexture(descriptor: blankDescriptor) else { return nil }
        backdropPipeline = backdrop
        groundPipeline = ground
        shadowPipeline = shadowPipe
        shadowDepthState = shadowDepthSt
        shadowMap = shadowTexObj
        glassPipeline = glassPipe
        prefilterPipeline = prefilterPipe
        brdfLut = lutTex
        blankEnvironment = blank
        if let cmd = queue.makeCommandBuffer(), let ce = cmd.makeComputeCommandEncoder() {
            ce.setComputePipelineState(brdfPipe)
            ce.setTexture(lutTex, index: 0)
            ce.dispatchThreadgroups(MTLSize(width: 16, height: 16, depth: 1), threadsPerThreadgroup: MTLSize(width: 8, height: 8, depth: 1))
            ce.endEncoding()
            cmd.commit()
        }
        picturePipeline = picture
        self.pictureState = pictureState
        linePipeline = line
        meshPipeline = mesh
        edgePipeline = edge
        meshPickPipeline = meshPick
        edgePickPipeline = edgePick
        let depth = MTLDepthStencilDescriptor()
        depth.depthCompareFunction = .greaterEqual
        depth.isDepthWriteEnabled = true
        let gridDepth = MTLDepthStencilDescriptor()
        gridDepth.depthCompareFunction = .greaterEqual
        gridDepth.isDepthWriteEnabled = false
        guard let gridState = device.makeDepthStencilState(descriptor: gridDepth) else { return nil }
        self.gridState = gridState
        let over = MTLDepthStencilDescriptor()
        over.depthCompareFunction = .always
        over.isDepthWriteEnabled = false
        guard let state = device.makeDepthStencilState(descriptor: depth), let overState = device.makeDepthStencilState(descriptor: over) else { return nil }
        depthState = state
        self.overState = overState
        super.init()
    }

    /// Replaces the GPU's copy of the design.
    func load(_ scene: SceneSnapshot) {
        bounds = scene.isEmpty ? nil : (scene.min, scene.max)
        bodies = scene.bodies.compactMap { b in
            var interleaved = [Float]()
            interleaved.reserveCapacity(b.positions.count * 2)
            for i in stride(from: 0, to: b.positions.count, by: 3) {
                interleaved += b.positions[i..<i + 3]
                interleaved += b.normals.count >= i + 3 ? Array(b.normals[i..<i + 3]) : [0, 0, 1]
            }
            guard !b.indices.isEmpty,
                  let v = device.makeBuffer(bytes: interleaved, length: interleaved.count * 4, options: .storageModeShared),
                  let ix = device.makeBuffer(bytes: b.indices, length: b.indices.count * 4, options: .storageModeShared),
                  let tf = device.makeBuffer(bytes: b.triFace.isEmpty ? [0] : b.triFace, length: max(b.triFace.count, 1) * 4, options: .storageModeShared)
            else { return nil }
            let e = b.edgeIDs.isEmpty ? nil : device.makeBuffer(bytes: b.edgePoints, length: b.edgePoints.count * 4, options: .storageModeShared)
            let ei = b.edgeIDs.isEmpty ? nil : device.makeBuffer(bytes: b.edgeIDs, length: b.edgeIDs.count * 4, options: .storageModeShared)
            let values = b.values.isEmpty ? nil : device.makeBuffer(bytes: b.values, length: b.values.count * 4, options: .storageModeShared)
            var gpu = GPUBody(vertices: v, indices: ix, indexCount: b.indices.count, triFace: tf, edges: e, edgeIDs: ei,
                              segments: b.edgeIDs.count, color: b.color, metallic: b.metallic, roughness: b.roughness,
                              ior: b.ior, transmission: b.transmission, clearcoat: b.clearcoat,
                              clearcoatRoughness: b.clearcoatRoughness, emission: b.emission,
                              texKind: b.texKind, tex: b.tex, values: values)
            if b.motion.count == b.positions.count, !b.motion.isEmpty {
                gpu.motion = device.makeBuffer(bytes: b.motion, length: b.motion.count * 4, options: .storageModeShared)
            }
            gpu.faces = b.faceLooks.compactMap { look in
                let face = b.indices(ofFace: look.face)
                guard !face.isEmpty, let buffer = device.makeBuffer(bytes: face, length: face.count * 4, options: .storageModeShared) else { return nil }
                return (buffer, face.count, look)
            }
            return gpu
        }
        pictures = scene.images.compactMap(picture)
    }

    /// A picture's triangles and texture (mipmapped, so a large one stays smooth far off).
    private func picture(_ image: SceneImage) -> GPUPicture? {
        let triangles = image.triangles
        guard !triangles.isEmpty, image.rgba.count >= image.width * image.height * 4 else { return nil }
        let floats = triangles.flatMap { [$0.position.x, $0.position.y, $0.position.z, $0.uv.x, $0.uv.y] }
        let d = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: .rgba8Unorm, width: image.width, height: image.height, mipmapped: true)
        d.usage = [.shaderRead]
        guard let vertices = device.makeBuffer(bytes: floats, length: floats.count * 4, options: .storageModeShared),
              let texture = device.makeTexture(descriptor: d) else { return nil }
        texture.replace(region: MTLRegionMake2D(0, 0, image.width, image.height), mipmapLevel: 0, withBytes: image.rgba, bytesPerRow: image.width * 4)
        if texture.mipmapLevelCount > 1, let cmd = queue.makeCommandBuffer(), let blit = cmd.makeBlitCommandEncoder() {
            blit.generateMipmaps(for: texture)
            blit.endEncoding()
            cmd.commit()
        }
        return GPUPicture(vertices: vertices, count: triangles.count, texture: texture, opacity: image.opacity)
    }

    /// The canvases and decals, over the faces they lie on and behind anything nearer.
    private func drawPictures(_ enc: MTLRenderCommandEncoder, _ base: Uniforms) {
        guard !pictures.isEmpty else { return }
        enc.setDepthStencilState(pictureState)
        enc.setRenderPipelineState(picturePipeline)
        enc.setCullMode(.none)
        for p in pictures {
            var u = PictureUniforms(viewProj: base.viewProj, clip: base.clip, opacity: p.opacity, sectioned: base.sectioned)
            enc.setVertexBuffer(p.vertices, offset: 0, index: 0)
            enc.setVertexBytes(&u, length: MemoryLayout<PictureUniforms>.stride, index: 1)
            enc.setFragmentBytes(&u, length: MemoryLayout<PictureUniforms>.stride, index: 1)
            enc.setFragmentTexture(p.texture, index: 0)
            enc.drawPrimitives(type: .triangle, vertexStart: 0, vertexCount: p.count)
        }
    }

    func mtkView(_ view: MTKView, drawableSizeWillChange size: CGSize) {
        onResize?()
    }

    private func uniforms(size: SIMD2<Double>) -> Uniforms {
        let aspect = size.x / max(size.y, 1)
        var u = Uniforms()
        let proj = camera.projectionMatrix(aspect: aspect, near: max(0.01, camera.depth(of: camera.focus) * 0.001))
        u.view = camera.viewMatrix()
        u.viewProj = proj * u.view
        u.eye = SIMD3<Float>(camera.eye)
        u.viewport = SIMD2<Float>(size)
        u.selectedCount = UInt32(min(selection.count, 256))
        if let s = section { u.sectioned = 1; u.clip = s }
        if let a = analysis { u.analysis = a.mode; u.stripes = a.stripeCount; u.pull = a.pull }
        // Hover kind 0 is "nothing": a hovered body is 4, as the shaders read it.
        if let h = hover { u.hoverKind = h.kind == .body ? 4 : h.kind.rawValue; u.hoverBody = UInt32(h.body); u.hoverIndex = UInt32(h.index) }
        if let (lo, hi) = bounds {
            let c = (lo + hi) * 0.5
            u.sceneOrigin = SIMD4(Float(c.x), Float(c.y), Float(c.z), 0)
        }
        if let s = studio, let env = prefilteredEnvironment ?? environment {
            u.studio = 1
            u.envIntensity = Float(s.intensity)
            u.exposure = Float(s.exposureScale)
            u.envLevels = Float(env.mipmapLevelCount)
            u.envRot = SIMD2(Float(cos(-s.rotation)), Float(sin(-s.rotation)))
        }
        return u
    }

    /// Loads lighting environment `preset` as a raw mipmapped texture (for backdrop + filtered
    /// importance sampling) and builds its GGX-prefiltered specular mip chain on the GPU.
    private func loadEnvironment(_ preset: String) -> (raw: MTLTexture, prefiltered: MTLTexture)? {
        var w: UInt32 = 0, h: UInt32 = 0
        guard tc_environment_size(preset, false, &w, &h), w > 0, h > 0 else { return nil }
        var texels = [Float](repeating: 0, count: Int(w * h) * 4)
        guard tc_environment_pixels(preset, false, &texels, UInt32(texels.count)) else { return nil }
        let d = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: .rgba16Float, width: Int(w), height: Int(h), mipmapped: true)
        d.usage = [.shaderRead]
        guard let raw = device.makeTexture(descriptor: d) else { return nil }
        raw.replace(region: MTLRegionMake2D(0, 0, Int(w), Int(h)), mipmapLevel: 0, withBytes: Self.halfFloats(texels), bytesPerRow: Int(w) * 8)

        let levels = min(7, Int(floor(log2(Double(min(Int(w), Int(h)))))) + 1)
        let pd = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: .rgba16Float, width: Int(w), height: Int(h), mipmapped: false)
        pd.mipmapLevelCount = levels
        pd.usage = [.shaderRead, .shaderWrite]
        pd.storageMode = .private
        guard let prefiltered = device.makeTexture(descriptor: pd) else { return (raw, raw) }

        if let cmd = queue.makeCommandBuffer() {
            if let blit = cmd.makeBlitCommandEncoder() {
                blit.generateMipmaps(for: raw)
                blit.copy(from: raw, sourceSlice: 0, sourceLevel: 0, sourceOrigin: MTLOrigin(x: 0, y: 0, z: 0),
                          sourceSize: MTLSize(width: Int(w), height: Int(h), depth: 1),
                          to: prefiltered, destinationSlice: 0, destinationLevel: 0, destinationOrigin: MTLOrigin(x: 0, y: 0, z: 0))
                blit.endEncoding()
            }
            if levels > 1, let ce = cmd.makeComputeCommandEncoder() {
                ce.setComputePipelineState(prefilterPipeline)
                ce.setTexture(raw, index: 0)
                let srcMaxMip = Float(max(raw.mipmapLevelCount - 1, 0))
                for level in 1..<levels {
                    let lw = max(1, Int(w) >> level), lh = max(1, Int(h) >> level)
                    guard let view = prefiltered.makeTextureView(pixelFormat: .rgba16Float, textureType: .type2D,
                                                                 levels: level..<(level + 1), slices: 0..<1) else { continue }
                    var pu = PrefilterUniforms(roughness: Float(level) / Float(levels - 1),
                                               srcWidth: Float(w), srcHeight: Float(h), srcMaxMip: srcMaxMip)
                    ce.setTexture(view, index: 1)
                    ce.setBytes(&pu, length: MemoryLayout<PrefilterUniforms>.stride, index: 0)
                    ce.dispatchThreadgroups(MTLSize(width: (lw + 7) / 8, height: (lh + 7) / 8, depth: 1),
                                            threadsPerThreadgroup: MTLSize(width: 8, height: 8, depth: 1))
                }
                ce.endEncoding()
            }
            cmd.commit()
        }
        return (raw, prefiltered)
    }

    /// Loads diffuse irradiance map for `preset`.
    private func loadIrradiance(_ preset: String) -> MTLTexture? {
        var w: UInt32 = 0, h: UInt32 = 0
        guard tc_environment_size(preset, true, &w, &h), w > 0, h > 0 else { return nil }
        var texels = [Float](repeating: 0, count: Int(w * h) * 4)
        guard tc_environment_pixels(preset, true, &texels, UInt32(texels.count)) else { return nil }
        let d = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: .rgba16Float, width: Int(w), height: Int(h), mipmapped: false)
        d.usage = [.shaderRead]
        guard let texture = device.makeTexture(descriptor: d) else { return nil }
        texture.replace(region: MTLRegionMake2D(0, 0, Int(w), Int(h)), mipmapLevel: 0, withBytes: Self.halfFloats(texels), bytesPerRow: Int(w) * 8)
        return texture
    }

    /// Dominant upper-hemisphere light of preset `preset`, for the viewport's cast ground shadow.
    private func loadKeyLight(_ preset: String) -> (direction: SIMD3<Double>, concentration: Float, spread: Float)? {
        var dir: [Float] = [0, 0, 1]
        var conc: Float = 0.5, spread: Float = 0.16
        guard tc_environment_key_light(preset, &dir, &conc, &spread) else { return nil }
        return (SIMD3(Double(dir[0]), Double(dir[1]), Double(dir[2])), conc, spread)
    }

    /// Renders visible bodies into the shadow depth map from the studio's brightest light.
    private func drawShadowPass(_ cmd: MTLCommandBuffer) -> ShadowProjection? {
        guard let s = studio, s.groundShadow, let (lo, hi) = bounds, !bodies.isEmpty else { return nil }
        let envDir = keyLight?.direction ?? SIMD3<Double>(0.4, -0.4, 0.8)
        let lightDir = ShadowProjection.worldLight(envDirection: envDir, rotation: s.rotation)
        let proj = ShadowProjection.build(min: lo, max: hi, lightDir: lightDir)
        let pass = MTLRenderPassDescriptor()
        pass.depthAttachment.texture = shadowMap
        pass.depthAttachment.loadAction = .clear
        pass.depthAttachment.clearDepth = 1.0
        pass.depthAttachment.storeAction = .store
        guard let enc = cmd.makeRenderCommandEncoder(descriptor: pass) else { return nil }
        enc.setRenderPipelineState(shadowPipeline)
        enc.setDepthStencilState(shadowDepthState)
        enc.setCullMode(.none)
        var su = ShadowUniforms(lightViewProj: proj.lightViewProj, clip: section ?? .zero, sectioned: section == nil ? 0 : 1)
        enc.setVertexBytes(&su, length: MemoryLayout<ShadowUniforms>.stride, index: 1)
        enc.setFragmentBytes(&su, length: MemoryLayout<ShadowUniforms>.stride, index: 1)
        for b in bodies where b.transmission <= 0.75 {
            var sway: Float = b.motion == nil ? 0 : swing
            enc.setVertexBuffer(b.vertices, offset: 0, index: 0)
            enc.setVertexBuffer(b.motion ?? b.vertices, offset: 0, index: 5)
            enc.setVertexBytes(&sway, length: 4, index: 6)
            enc.drawIndexedPrimitives(type: .triangle, indexCount: b.indexCount, indexType: .uint32, indexBuffer: b.indices, indexBufferOffset: 0)
        }
        enc.endEncoding()
        return proj
    }

    /// `values` as IEEE half floats, for a half-float texture.
    private static func halfFloats(_ values: [Float]) -> [UInt16] {
        var src = values
        let count = src.count
        var halves = [UInt16](repeating: 0, count: count)
        src.withUnsafeMutableBytes { from in
            halves.withUnsafeMutableBytes { to in
                var a = vImage_Buffer(data: from.baseAddress, height: 1, width: vImagePixelCount(count), rowBytes: from.count)
                var b = vImage_Buffer(data: to.baseAddress, height: 1, width: vImagePixelCount(count), rowBytes: to.count)
                _ = vImageConvert_PlanarFtoPlanar16F(&a, &b, vImage_Flags(kvImageNoFlags))
            }
        }
        return halves
    }

    /// The studio's backdrop (the environment, a colour or a checker) and the ground shadow
    /// (cast from the environment's brightest light plus soft contact shadow), unless switched off.
    private func drawStudio(_ enc: MTLRenderCommandEncoder, _ u: Uniforms, shadow: ShadowProjection?) {
        guard let s = studio else { return }
        let env = environment ?? blankEnvironment
        var b = BackdropUniforms(inverseViewProj: u.viewProj.inverse, eye: u.eye, kind: 0, color: .zero,
                                 envIntensity: u.envIntensity, envRot: u.envRot, exposure: u.exposure, envLevels: u.envLevels)
        switch s.background {
        case .environment: b.kind = environment == nil ? 1 : 0; b.color = SIMD3(repeating: 0.2)
        case .color(let c): b.kind = 1; b.color = SIMD3<Float>(c)
        case .checker: b.kind = 2
        }
        enc.setDepthStencilState(overState)
        enc.setRenderPipelineState(backdropPipeline)
        enc.setFragmentBytes(&b, length: MemoryLayout<BackdropUniforms>.stride, index: 0)
        enc.setFragmentTexture(env, index: 0)
        enc.drawPrimitives(type: .triangle, vertexStart: 0, vertexCount: 3)
        guard s.groundShadow, let (lo, hi) = bounds, let proj = shadow else { return }
        let half = SIMD2<Float>(Float(hi.x - lo.x), Float(hi.y - lo.y)) * 0.5
        let conc = Double(keyLight?.concentration ?? 0.5)
        let spread = Double(keyLight?.spread ?? 0.16)
        let castStrength = Float(0.16 + 0.26 * conc)
        let contactStrength = Float(0.28 - 0.12 * conc)
        let penumbraScale = Float(tan(spread) * Double(proj.mapDepth) / max(Double(proj.mapWidth), 1.0))
        var g = GroundUniforms(viewProj: u.viewProj, lightViewProj: proj.lightViewProj,
                               centre: SIMD4(Float((lo.x + hi.x) / 2), Float((lo.y + hi.y) / 2), Float(lo.z), 0.0025),
                               extent: SIMD4(max(half.x, 1), max(half.y, 1), castStrength, contactStrength),
                               quad: SIMD4(proj.quadMin.x, proj.quadMin.y, proj.quadMax.x, proj.quadMax.y),
                               eye: SIMD4(u.eye.x, u.eye.y, u.eye.z, penumbraScale))
        enc.setDepthStencilState(gridState)
        enc.setRenderPipelineState(groundPipeline)
        enc.setVertexBytes(&g, length: MemoryLayout<GroundUniforms>.stride, index: 0)
        enc.setFragmentBytes(&g, length: MemoryLayout<GroundUniforms>.stride, index: 0)
        enc.setFragmentTexture(shadowMap, index: 0)
        enc.drawPrimitives(type: .triangleStrip, vertexStart: 0, vertexCount: 4)
    }

    /// The selection as pick ids, as the shaders compare them.
    private var selectedIDs: [UInt32] {
        let ids = selection.prefix(256).map { $0.kind.rawValue << 30 | (UInt32($0.body) & 0x3FF) << 20 | (UInt32($0.index) & 0xFFFFF) }
        return ids.isEmpty ? [0] : Array(ids)
    }

    private func applyMaterial(_ u: inout Uniforms, from b: GPUBody) {
        u.color = b.color
        u.metallic = b.metallic
        u.roughness = b.roughness
        u.ior = b.ior
        u.transmission = b.transmission
        u.clearcoat = b.clearcoat
        u.clearcoatRoughness = b.clearcoatRoughness
        u.emission = SIMD4(b.emission.x, b.emission.y, b.emission.z, 0)
        u.texKind = b.texKind
        u.tex = b.tex
    }

    private func applyMaterial(_ u: inout Uniforms, from look: FaceLook) {
        u.color = look.color
        u.metallic = look.metallic
        u.roughness = look.roughness
        u.ior = look.ior
        u.transmission = look.transmission
        u.clearcoat = look.clearcoat
        u.clearcoatRoughness = look.clearcoatRoughness
        u.emission = SIMD4(look.emission.x, look.emission.y, look.emission.z, 0)
        u.texKind = look.texKind
        u.tex = look.tex
    }

    private func encode(_ enc: MTLRenderCommandEncoder, _ base: Uniforms, pick: Bool) {
        enc.setDepthStencilState(depthState)
        let ids = selectedIDs
        enc.setFragmentBytes(ids, length: ids.count * 4, index: 3)
        enc.setFragmentTexture(prefilteredEnvironment ?? environment ?? blankEnvironment, index: 0)
        enc.setFragmentTexture(irradiance ?? blankEnvironment, index: 1)
        enc.setFragmentTexture(brdfLut, index: 2)
        enc.setVertexBytes(ids, length: ids.count * 4, index: 3)
        enc.setCullMode(.none)
        // The engine's triangles wind counter-clockwise seen from outside; Metal's default is
        // clockwise, which would light every face from behind.
        enc.setFrontFacing(.counterClockwise)
        var hasGlass = false
        for (i, b) in bodies.enumerated() {
            let bodyGlass = !pick && b.values == nil && base.analysis == 0 && b.transmission > 0.01
            if bodyGlass { hasGlass = true }
            if !pick, b.values == nil, base.analysis == 0, b.faces.contains(where: { $0.look.transmission > 0.01 }) { hasGlass = true }
            var u = base
            u.body = UInt32(i)
            applyMaterial(&u, from: b)
            u.hasValues = b.values == nil ? 0 : 1
            enc.setRenderPipelineState(pick ? meshPickPipeline : meshPipeline)
            enc.setVertexBuffer(b.vertices, offset: 0, index: 0)
            // A result per vertex, or the vertices again as a stand-in the shader ignores.
            enc.setVertexBuffer(b.values ?? b.vertices, offset: 0, index: 4)
            // A swinging body's movement, scaled by where the swing is now (none: not moved).
            var sway: Float = b.motion == nil ? 0 : swing
            enc.setVertexBuffer(b.motion ?? b.vertices, offset: 0, index: 5)
            enc.setVertexBytes(&sway, length: 4, index: 6)
            enc.setFragmentBuffer(b.triFace, offset: 0, index: 2)
            if !bodyGlass {
                enc.setVertexBytes(&u, length: MemoryLayout<Uniforms>.stride, index: 1)
                enc.setFragmentBytes(&u, length: MemoryLayout<Uniforms>.stride, index: 1)
                enc.drawIndexedPrimitives(type: .triangle, indexCount: b.indexCount, indexType: .uint32, indexBuffer: b.indices, indexBufferOffset: 0)
            }
            // A face's own opaque material: drawn at the same depth (glass face overrides go in the glass pass).
            guard !pick, b.values == nil else { continue }
            for f in b.faces where f.look.transmission <= 0.01 || base.analysis != 0 {
                applyMaterial(&u, from: f.look)
                enc.setVertexBytes(&u, length: MemoryLayout<Uniforms>.stride, index: 1)
                enc.setFragmentBytes(&u, length: MemoryLayout<Uniforms>.stride, index: 1)
                enc.drawIndexedPrimitives(type: .triangle, indexCount: f.count, indexType: .uint32, indexBuffer: f.indices, indexBufferOffset: 0)
            }
        }
        // Transmissive glass and translucent plastics: drawn after opaque geometry in two passes
        // (back faces first, then front faces) so inner walls and parts behind show through cleanly.
        if hasGlass {
            enc.setDepthStencilState(gridState)
            enc.setRenderPipelineState(glassPipeline)
            for cull in [MTLCullMode.front, MTLCullMode.back] {
                enc.setCullMode(cull)
                for (i, b) in bodies.enumerated() where b.values == nil {
                    var u = base
                    u.body = UInt32(i)
                    u.hasValues = 0
                    var sway: Float = b.motion == nil ? 0 : swing
                    let hasGlassFace = b.faces.contains { $0.look.transmission > 0.01 }
                    guard b.transmission > 0.01 || hasGlassFace else { continue }
                    enc.setVertexBuffer(b.vertices, offset: 0, index: 0)
                    enc.setVertexBuffer(b.vertices, offset: 0, index: 4)
                    enc.setVertexBuffer(b.motion ?? b.vertices, offset: 0, index: 5)
                    enc.setVertexBytes(&sway, length: 4, index: 6)
                    enc.setFragmentBuffer(b.triFace, offset: 0, index: 2)
                    if b.transmission > 0.01 {
                        applyMaterial(&u, from: b)
                        enc.setVertexBytes(&u, length: MemoryLayout<Uniforms>.stride, index: 1)
                        enc.setFragmentBytes(&u, length: MemoryLayout<Uniforms>.stride, index: 1)
                        enc.drawIndexedPrimitives(type: .triangle, indexCount: b.indexCount, indexType: .uint32, indexBuffer: b.indices, indexBufferOffset: 0)
                    }
                    for f in b.faces where f.look.transmission > 0.01 {
                        applyMaterial(&u, from: f.look)
                        enc.setVertexBytes(&u, length: MemoryLayout<Uniforms>.stride, index: 1)
                        enc.setFragmentBytes(&u, length: MemoryLayout<Uniforms>.stride, index: 1)
                        enc.drawIndexedPrimitives(type: .triangle, indexCount: f.count, indexType: .uint32, indexBuffer: f.indices, indexBufferOffset: 0)
                    }
                }
            }
            enc.setCullMode(.none)
            enc.setDepthStencilState(depthState)
        }
        // The studio shows the model as a render does: no edges drawn (picking still finds them).
        // A swinging body's edges would stay behind at rest: not drawn while it swings.
        for (i, b) in bodies.enumerated() where (pick || studio == nil) && b.motion == nil {
            guard let edges = b.edges, let ids = b.edgeIDs, b.segments > 0 else { continue }
            var u = base
            u.body = UInt32(i)
            enc.setRenderPipelineState(pick ? edgePickPipeline : edgePipeline)
            enc.setVertexBuffer(edges, offset: 0, index: 0)
            enc.setVertexBuffer(ids, offset: 0, index: 2)
            enc.setVertexBytes(&u, length: MemoryLayout<Uniforms>.stride, index: 1)
            enc.setFragmentBytes(&u, length: MemoryLayout<Uniforms>.stride, index: 1)
            enc.drawPrimitives(type: .triangleStrip, vertexStart: 0, vertexCount: 4, instanceCount: b.segments)
        }
    }

    func draw(in view: MTKView) {
        let ground = lightView ? ViewInk.lightGround : SIMD3(40.0 / 255, 40.0 / 255, 45.0 / 255)
        view.clearColor = MTLClearColor(red: ground.x, green: ground.y, blue: ground.z, alpha: 1)
        guard let pass = view.currentRenderPassDescriptor, let drawable = view.currentDrawable,
              let cmd = queue.makeCommandBuffer() else { return }
        let size = SIMD2<Double>(Double(view.drawableSize.width), Double(view.drawableSize.height))
        var u = uniforms(size: size)
        u.edgeWidth = Float(1.25 * scale)
        // A body swinging in a natural mode draws continuously; otherwise only when asked.
        let swinging = bodies.contains { $0.motion != nil }
        if swinging, let (lo, hi) = bounds {
            swing = ModeSwing.amplitude(time: ProcessInfo.processInfo.systemUptime, modelSize: simd_length(hi - lo))
        } else {
            swing = 0
        }
        if view.isPaused == swinging {
            view.enableSetNeedsDisplay = !swinging
            view.isPaused = !swinging
        }
        let shadowProj = backdropOnly ? nil : drawShadowPass(cmd)
        guard let enc = cmd.makeRenderCommandEncoder(descriptor: pass) else { return }
        drawStudio(enc, u, shadow: shadowProj)
        if !backdropOnly {
            // The ground grid first, writing no depth: the model always covers it, as a ground
            // under it should, even where a part dips below the grid's plane.
            if studio == nil { drawLines(enc, gridLines, buffers: gridBuffers, state: gridState, viewProj: u.viewProj, size: size) }
            encode(enc, u, pick: false)
            drawPictures(enc, u)
            drawOverlays(enc, viewProj: u.viewProj, size: size)
        }
        enc.endEncoding()
        cmd.present(drawable)
        cmd.commit()
        onDraw?()
    }

    private struct LineUniforms {
        var viewProj: simd_float4x4
        var viewport: SIMD2<Float>
        var width: Float
        var color: SIMD4<Float>
    }

    private func drawOverlays(_ enc: MTLRenderCommandEncoder, viewProj: simd_float4x4, size: SIMD2<Double>) {
        drawLines(enc, sceneLines, buffers: sceneLineBuffers, state: gridState, viewProj: viewProj, size: size)
        drawLines(enc, overlays, state: overState, viewProj: viewProj, size: size)
    }

    private func drawLines(_ enc: MTLRenderCommandEncoder, _ sets: [(points: [Float], color: SIMD4<Float>, width: Float)],
                           buffers: [MTLBuffer?] = [], state: MTLDepthStencilState, viewProj: simd_float4x4, size: SIMD2<Double>) {
        enc.setDepthStencilState(state)
        enc.setRenderPipelineState(linePipeline)
        for (i, o) in sets.enumerated() where o.points.count >= 6 {
            var lu = LineUniforms(viewProj: viewProj, viewport: SIMD2<Float>(size), width: o.width * Float(scale),
                                  color: ViewInk.line(o.color, light: lightView))
            if o.points.count * 4 <= 4096 {
                enc.setVertexBytes(o.points, length: o.points.count * 4, index: 0)
            } else if let b = (i < buffers.count ? buffers[i] : nil) ?? device.makeBuffer(bytes: o.points, length: o.points.count * 4, options: .storageModeShared) {
                enc.setVertexBuffer(b, offset: 0, index: 0)
            } else { continue }
            enc.setVertexBytes(&lu, length: MemoryLayout<LineUniforms>.stride, index: 1)
            enc.setFragmentBytes(&lu, length: MemoryLayout<LineUniforms>.stride, index: 1)
            enc.drawPrimitives(type: .triangleStrip, vertexStart: 0, vertexCount: 4, instanceCount: o.points.count / 6)
        }
    }

    /// What is under screen point `p` (view points) within `radius` points: the nearest edge
    /// within `edgeRadius` wins (a fingertip is wider than any edge), else the face under the
    /// point, else the nearest face within the radius. Renders a pick pass of ids and depths and
    /// reads back only the window around the finger.
    func pick(at p: CGPoint, viewSize: CGSize, radius: Double = 22, edgeRadius: Double = 14, kinds: Set<Pick.Kind> = [.face, .edge]) -> Pick? {
        let w = Int(viewSize.width * scale), h = Int(viewSize.height * scale)
        guard w > 0, h > 0, !bodies.isEmpty else { return nil }
        guard let (ids, depths, z) = pickTargets(w, h), let cmd = queue.makeCommandBuffer() else { return nil }
        let pass = MTLRenderPassDescriptor()
        pass.colorAttachments[0].texture = ids
        pass.colorAttachments[0].loadAction = .clear
        pass.colorAttachments[0].clearColor = MTLClearColor(red: 0, green: 0, blue: 0, alpha: 0)
        pass.colorAttachments[0].storeAction = .store
        pass.colorAttachments[1].texture = depths
        pass.colorAttachments[1].loadAction = .clear
        pass.colorAttachments[1].storeAction = .store
        pass.depthAttachment.texture = z
        pass.depthAttachment.loadAction = .clear
        pass.depthAttachment.clearDepth = 0
        pass.depthAttachment.storeAction = .dontCare
        guard let enc = cmd.makeRenderCommandEncoder(descriptor: pass) else { return nil }
        var u = uniforms(size: SIMD2(Double(w), Double(h)))
        u.edgeWidth = Float(3 * scale)
        encode(enc, u, pick: true)
        enc.endEncoding()

        // Read back the window around the finger.
        let r = Int(radius * scale)
        let cx = Int(Double(p.x) * scale), cy = Int(Double(p.y) * scale)
        let x0 = max(0, cx - r), y0 = max(0, cy - r), x1 = min(w - 1, cx + r), y1 = min(h - 1, cy + r)
        guard x1 >= x0, y1 >= y0 else { return nil }
        let ww = x1 - x0 + 1, hh = y1 - y0 + 1
        guard let idOut = device.makeBuffer(length: ww * hh * 4, options: .storageModeShared),
              let zOut = device.makeBuffer(length: ww * hh * 4, options: .storageModeShared),
              let blit = cmd.makeBlitCommandEncoder() else { return nil }
        let origin = MTLOrigin(x: x0, y: y0, z: 0), size = MTLSize(width: ww, height: hh, depth: 1)
        blit.copy(from: ids, sourceSlice: 0, sourceLevel: 0, sourceOrigin: origin, sourceSize: size,
                  to: idOut, destinationOffset: 0, destinationBytesPerRow: ww * 4, destinationBytesPerImage: ww * hh * 4)
        blit.copy(from: depths, sourceSlice: 0, sourceLevel: 0, sourceOrigin: origin, sourceSize: size,
                  to: zOut, destinationOffset: 0, destinationBytesPerRow: ww * 4, destinationBytesPerImage: ww * hh * 4)
        blit.endEncoding()
        cmd.commit()
        cmd.waitUntilCompleted()

        let idp = idOut.contents().bindMemory(to: UInt32.self, capacity: ww * hh)
        let zp = zOut.contents().bindMemory(to: Float.self, capacity: ww * hh)
        let samples = PickWindow(width: ww, height: hh, centre: (cx - x0, cy - y0), ids: Array(UnsafeBufferPointer(start: idp, count: ww * hh)),
                                 depths: Array(UnsafeBufferPointer(start: zp, count: ww * hh)))
        guard let hit = samples.best(edgeTight: 6 * scale, edgeRadius: edgeRadius * scale, radius: radius * scale, kinds: kinds) else { return nil }
        let pixel = SIMD2<Double>(Double(x0 + hit.x) / scale, Double(y0 + hit.y) / scale)
        let ray = camera.ray(through: pixel, size: SIMD2(Double(viewSize.width), Double(viewSize.height)))
        let along = Double(hit.depth) / max(simd_dot(ray.direction, -camera.back), 1e-9)
        return Pick(kind: hit.kind, body: hit.body, index: hit.index, point: ray.origin + ray.direction * along)
    }

    /// The pick pass's targets, made once per view size and kept: a hover picks at every move of
    /// the pointer, and full-screen textures each time were tens of megabytes. Safe to reuse:
    /// `pick` waits for its pass to finish before it returns.
    private var pickCache: (w: Int, h: Int, ids: MTLTexture, depths: MTLTexture, z: MTLTexture)?

    private func pickTargets(_ w: Int, _ h: Int) -> (MTLTexture, MTLTexture, MTLTexture)? {
        if let c = pickCache, c.w == w, c.h == h { return (c.ids, c.depths, c.z) }
        let target = { (format: MTLPixelFormat, storage: MTLStorageMode) -> MTLTexture? in
            let d = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: format, width: w, height: h, mipmapped: false)
            d.usage = [.renderTarget]
            d.storageMode = storage
            return self.device.makeTexture(descriptor: d)
        }
        guard let ids = target(.r32Uint, .private), let depths = target(.r32Float, .private), let z = target(.depth32Float, .memoryless) else { return nil }
        pickCache = (w, h, ids, depths, z)
        return (ids, depths, z)
    }
}

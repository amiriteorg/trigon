import AVFoundation
import CoreGraphics
import ImageIO
import SwiftUI

/// What the Animation workspace's clip shows.
enum ClipKind: String, CaseIterable {
    case turntable = "Turntable", motion = "Motion"
}

/// The Animation panel: the clip (frames, rate; a turntable's turn, or a motion study's joint
/// and its travel), a live preview in the viewport, and the clip rendered frame by frame with
/// Trigon's path tracer into a movie.
struct AnimationPanel: View {
    let clip: Clip
    var set: (Clip) -> Void
    @Binding var kind: ClipKind
    @Binding var motion: MotionSetup
    /// A turntable that explodes the design as it turns (out and back, to the latest exploded
    /// view), in the rendered clip.
    @Binding var explode: Bool
    let joints: [String]
    let playing: Bool
    var play: () -> Void
    let progress: (done: Int, total: Int)?
    var render: () -> Void
    var cancel: () -> Void
    let movie: URL?
    let error: String?
    var close: () -> Void

    var body: some View {
        PanelPane(icon: "tg_ws_animate", title: "Animation", close: close) {
            PanelSection("Clip") {
                Picker("Clip", selection: $kind) { ForEach(ClipKind.allCases, id: \.self) { Text($0.rawValue).tag($0) } }
                    .labelsHidden().pickerStyle(.segmented).disabled(playing || progress != nil)
                PanelField("Length", labelWidth: 64) {
                    Picker("Length", selection: Binding(get: { clip.frames }, set: { var c = clip; c.frames = $0; set(c) })) {
                        ForEach([2, 3, 5, 8], id: \.self) { s in Text("\(s) s").tag(s * clip.fps) }
                    }
                    .labelsHidden().pickerStyle(.segmented)
                }
                PanelField("Rate", labelWidth: 64) {
                    Picker("Rate", selection: Binding(get: { clip.fps }, set: { fps in
                        var c = clip; c.frames = Int((clip.seconds * Double(fps)).rounded()); c.fps = fps; set(c)
                    })) {
                        ForEach([24, 30, 60], id: \.self) { Text("\($0) fps").tag($0) }
                    }
                    .labelsHidden().pickerStyle(.segmented)
                }
            }
            PanelSection(kind == .turntable ? "Turntable" : "Motion", divider: true) {
                if kind == .turntable {
                    PanelField("Turn", labelWidth: 64) {
                        Picker("Turn", selection: Binding(get: { clip.turn }, set: { var c = clip; c.turn = $0; set(c) })) {
                            Text("90°").tag(90.0); Text("180°").tag(180.0); Text("360°").tag(360.0); Text("720°").tag(720.0)
                        }
                        .labelsHidden().pickerStyle(.segmented)
                    }
                    PanelField("Explode", labelWidth: 64) {
                        Toggle("", isOn: $explode).labelsHidden().fixedSize().tint(Theme.accent).accessibilityLabel("Explode as it turns")
                    }
                    if explode {
                        Text("The parts move out to the latest exploded view and back as it turns (Assemble ▸ Exploded View makes one); in the rendered clip.")
                            .font(Theme.font(.caption)).foregroundStyle(Theme.dim).fixedSize(horizontal: false, vertical: true)
                    }
                } else if joints.isEmpty {
                    Text("No joints yet: make components and join them (Solid ▸ Assemble), then drive one here.")
                        .font(Theme.font(.caption)).foregroundStyle(Theme.dim)
                } else {
                    PanelField("Joint", labelWidth: 64) {
                        Picker("Joint", selection: $motion.joint) { ForEach(joints, id: \.self) { Text($0).tag($0) } }
                            .labelsHidden().pickerStyle(.menu).tint(Theme.text)
                    }
                    HStack(spacing: Theme.Space.lg) {
                        number("From", $motion.from)
                        number("To", $motion.to)
                    }
                    Text("Degrees for a turn, millimetres for a slide.").font(Theme.font(.caption)).foregroundStyle(Theme.dim)
                }
                Text(String(format: "%d frames, %.1f s", clip.frames, clip.seconds)).font(Theme.font(.caption)).foregroundStyle(Theme.dim)
            }
        } footer: {
            HStack(spacing: Theme.Space.md) {
                Button(action: play) {
                    Label(playing ? "Stop" : "Preview", systemImage: playing ? "stop.fill" : "play.fill")
                        .font(Theme.font(.title, weight: .semibold)).frame(maxWidth: .infinity).padding(.vertical, Theme.Space.md)
                        .background(Theme.field, in: RoundedRectangle(cornerRadius: Theme.Radius.chip))
                }
                .disabled(progress != nil || !ready)
                Button(action: progress == nil ? render : cancel) {
                    Text(progress.map { "Cancel \($0.done)/\($0.total)" } ?? "Render Clip")
                        .font(Theme.font(.title, weight: .semibold)).frame(maxWidth: .infinity).padding(.vertical, Theme.Space.md)
                        .foregroundStyle(Theme.graphite)
                        .background(Theme.accent, in: RoundedRectangle(cornerRadius: Theme.Radius.chip))
                }
                .disabled(progress == nil && !ready)
            }
            .buttonStyle(.plain)
            if let p = progress {
                ProgressView(value: Double(p.done), total: Double(max(p.total, 1))).tint(Theme.accent)
            }
            if let movie {
                ShareLink(item: movie) { Label("Share \(movie.lastPathComponent)", systemImage: "square.and.arrow.up") }
                    .font(Theme.font(.body, weight: .semibold)).buttonStyle(.plain)
            }
            if let error { Text(error).font(Theme.font(.caption)).foregroundStyle(Theme.dim) }
        }
    }

    /// A turntable is always ready; a motion study once it has a joint.
    private var ready: Bool { kind == .turntable || joints.contains(motion.joint) }

    private func number(_ label: String, _ value: Binding<Double>) -> some View {
        row(label) {
            TextField(label, value: value, format: .number)
                .textFieldStyle(.plain).font(Theme.font(.body, monospacedDigits: true))
                #if os(iOS)
                .keyboardType(.numbersAndPunctuation)
                #endif
                .padding(.horizontal, Theme.Space.md).padding(.vertical, Theme.Space.sm)
                .background(Theme.field, in: RoundedRectangle(cornerRadius: Theme.Radius.field))
        }
    }

    private func row<C: View>(_ label: String, @ViewBuilder _ content: () -> C) -> some View {
        VStack(alignment: .leading, spacing: Theme.Space.sm) {
            Text(label).font(Theme.font(.caption)).foregroundStyle(Theme.dim)
            content()
        }
    }
}

/// Writes rendered frames (PNG files) into an H.264 QuickTime movie.
enum MovieWriter {
    enum Failure: LocalizedError {
        case setup(String)
        var errorDescription: String? { if case let .setup(why) = self { why } else { nil } }
    }

    static func write(frames: [URL], fps: Int, to url: URL) async throws {
        guard let first = frames.first, let size = image(first).map({ CGSize(width: $0.width, height: $0.height) }) else {
            throw Failure.setup("no frames to write")
        }
        try? FileManager.default.removeItem(at: url)
        let writer = try AVAssetWriter(outputURL: url, fileType: .mov)
        // H.264 wants even dimensions.
        let w = Int(size.width) & ~1, h = Int(size.height) & ~1
        let input = AVAssetWriterInput(mediaType: .video, outputSettings: [
            AVVideoCodecKey: AVVideoCodecType.h264, AVVideoWidthKey: w, AVVideoHeightKey: h,
        ])
        input.expectsMediaDataInRealTime = false
        let adaptor = AVAssetWriterInputPixelBufferAdaptor(assetWriterInput: input, sourcePixelBufferAttributes: [
            kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA, kCVPixelBufferWidthKey as String: w, kCVPixelBufferHeightKey as String: h,
        ])
        guard writer.canAdd(input) else { throw Failure.setup("cannot write the movie") }
        writer.add(input)
        guard writer.startWriting() else { throw writer.error ?? Failure.setup("cannot start the movie") }
        writer.startSession(atSourceTime: .zero)
        for (i, frame) in frames.enumerated() {
            while !input.isReadyForMoreMediaData { try await Task.sleep(nanoseconds: 2_000_000) }
            guard let img = image(frame), let pool = adaptor.pixelBufferPool else { continue }
            var buffer: CVPixelBuffer?
            CVPixelBufferPoolCreatePixelBuffer(nil, pool, &buffer)
            guard let buffer else { continue }
            CVPixelBufferLockBaseAddress(buffer, [])
            if let ctx = CGContext(data: CVPixelBufferGetBaseAddress(buffer), width: w, height: h, bitsPerComponent: 8,
                                   bytesPerRow: CVPixelBufferGetBytesPerRow(buffer), space: CGColorSpaceCreateDeviceRGB(),
                                   bitmapInfo: CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue) {
                ctx.draw(img, in: CGRect(x: 0, y: 0, width: w, height: h))
            }
            CVPixelBufferUnlockBaseAddress(buffer, [])
            adaptor.append(buffer, withPresentationTime: CMTime(value: CMTimeValue(i), timescale: CMTimeScale(fps)))
        }
        input.markAsFinished()
        await writer.finishWriting()
        if writer.status != .completed { throw writer.error ?? Failure.setup("the movie did not finish") }
    }

    private static func image(_ url: URL) -> CGImage? {
        guard let src = CGImageSourceCreateWithURL(url as CFURL, nil) else { return nil }
        return CGImageSourceCreateImageAtIndex(src, 0, nil)
    }
}

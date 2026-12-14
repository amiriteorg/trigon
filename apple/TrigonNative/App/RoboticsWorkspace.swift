import SwiftUI
import UniformTypeIdentifiers

/// The Robotics workspace's panel: the robot's joints to drive, a dynamic run under gravity
/// played back in real time, and robots in (URDF) and out (URDF, SDF, MJCF).
struct RoboticsPanel: View {
    @ObservedObject var document: TrigonDocument
    var undo: UndoManager?
    /// The design's name, for exported files; and where a file goes to be shared.
    var name: String
    var share: (URL) -> Void
    var close: () -> Void = {}
    @State private var joints: [RobotJoint] = []
    @State private var dragging: [String: Double] = [:]
    @State private var seconds = 2.0
    @State private var gravity = true
    @State private var run: RobotRun?
    @State private var time: Double?
    @State private var player: Task<Void, Never>?
    @State private var running = false
    @State private var importing = false

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            PanelHeader(icon: "tg_ws_robot", title: "Robot", close: close)
            jointsSection
            Rectangle().fill(Theme.border).frame(height: 1)
            simulateSection
            Rectangle().fill(Theme.border).frame(height: 1)
            filesSection
        }
        .padding(14)
        .frame(width: Theme.panelWidth)
        .foregroundStyle(Theme.text)
        .glassPane()
        .task(id: document.scene.revision) { await reload() }
        .onDisappear { stop(rest: true) }
        .fileImporter(isPresented: $importing, allowedContentTypes: [UTType(filenameExtension: "urdf") ?? .xml, .xml, .folder]) { result in
            if case let .success(url) = result { Task { await importRobot(url) } }
        }
    }

    // MARK: Joints

    @ViewBuilder private var jointsSection: some View {
        SectionCaption("JOINTS")
        if joints.isEmpty {
            Text("No joints yet: import a URDF robot below, or join parts in Design (Assemble > Joint).")
                .font(.system(size: 11)).foregroundStyle(Theme.dim).fixedSize(horizontal: false, vertical: true)
        }
        ForEach(joints) { j in
            VStack(alignment: .leading, spacing: 2) {
                HStack {
                    Text(j.name).font(.system(size: 12)).lineLimit(1)
                    Spacer()
                    Text(String(format: "%.1f %@", dragging[j.name] ?? j.value, j.unit)).font(.system(size: 11).monospacedDigit()).foregroundStyle(Theme.dim)
                }
                Slider(value: Binding(get: { dragging[j.name] ?? j.value }, set: { dragging[j.name] = $0 }), in: j.range) { editing in
                    // Driven once, when let go: one undo step.
                    guard !editing, let v = dragging[j.name] else { return }
                    let settled = stop(rest: true)
                    let (c, p) = j.drive(to: v)
                    Task { await settled.value; await document.run(c, p, undo: undo); dragging[j.name] = nil }
                }
                .tint(Theme.accent)
                .disabled(running)
            }
        }
    }

    // MARK: Simulate

    @ViewBuilder private var simulateSection: some View {
        SectionCaption("SIMULATE")
        Stepper(value: $seconds, in: 0.5...30, step: 0.5) { Text(String(format: "%.1f s", seconds)).font(.system(size: 12)) }
        Toggle("Gravity", isOn: $gravity).font(.system(size: 12)).tint(Theme.accent)
        HStack(spacing: 8) {
            Button(running ? "Stop" : "Run") { if running { stop(rest: false) } else { start() } }
                .buttonStyle(.plain).font(.system(size: 12, weight: .semibold))
                .padding(.horizontal, 14).frame(height: 30).background(Theme.field, in: RoundedRectangle(cornerRadius: 7))
                .disabled(joints.isEmpty)
            if run != nil {
                Button("Reset") { stop(rest: true) }.buttonStyle(.plain).font(.system(size: 12)).foregroundStyle(Theme.dim)
            }
            Spacer()
            if let time { Text(String(format: "t = %.2f s", time)).font(.system(size: 11).monospacedDigit()).foregroundStyle(Theme.dim) }
        }
        if let run, run.impacts > 0 {
            Text("\(run.impacts) end-stop impact\(run.impacts == 1 ? "" : "s")").font(.system(size: 11)).foregroundStyle(Theme.dim)
        }
    }

    // MARK: Files

    @ViewBuilder private var filesSection: some View {
        SectionCaption("ROBOT FILES")
        Button { importing = true } label: { Label("Import URDF…", systemImage: "square.and.arrow.down").font(.system(size: 12)) }
            .buttonStyle(.plain)
        Text("Pick the .urdf file, or its folder when it uses mesh files.").font(.system(size: 10)).foregroundStyle(Theme.dim)
        HStack(spacing: 10) {
            ForEach(RobotFile.allCases) { kind in
                Button { Task { await export(kind) } } label: { Label(kind.rawValue, systemImage: "square.and.arrow.up").font(.system(size: 12)) }
                    .buttonStyle(.plain)
            }
        }
        .disabled(joints.isEmpty)
    }

    // MARK: Actions

    private func reload() async {
        guard !running else { return }
        joints = (await document.query("joint.list", ["quiet": true]) as? [String: Any]).map(RobotJoint.all) ?? []
    }

    /// Runs the simulation and plays it back in real time.
    private func start() {
        let settled = stop(rest: true)
        running = true
        let (c, p) = RobotRun.command(seconds: seconds, frames: max(Int(seconds * 30), 1), gravity: gravity)
        player = Task {
            // From the design at rest, never from the last run's pose.
            await settled.value
            guard let json = await document.query(c, p) as? [String: Any] else {
                document.explain("The robot could not be simulated: are its parts joined, and one grounded?")
                running = false
                return
            }
            let result = RobotRun(json)
            run = result
            let clock = ContinuousClock(), began = clock.now
            for frame in result.frames {
                if Task.isCancelled { break }
                let due = began + .milliseconds(Int(frame.time * 1000))
                if clock.now < due { try? await Task.sleep(until: due, clock: clock) }
                // Stopped while waiting: no pose after the stop (it would land after the rest).
                if Task.isCancelled { break }
                await document.poseRobot(frame)
                time = frame.time
            }
            // A stopped playback leaves `running` to whatever stopped it (a new run may have begun).
            if !Task.isCancelled { running = false }
        }
    }

    /// Stops the playback; with `rest`, the design goes back to where it was before the run.
    /// The task returned ends once the playback has posed its last frame and the design has
    /// rested: whatever comes next waits for it, so no late pose lands on top.
    @discardableResult
    private func stop(rest: Bool) -> Task<Void, Never> {
        let playing = player
        playing?.cancel()
        player = nil
        running = false
        let resting = rest && run != nil
        if resting {
            run = nil
            time = nil
        }
        return Task {
            await playing?.value
            if resting { await document.rest() }
        }
    }

    private func importRobot(_ picked: URL) async {
        let lent = picked.startAccessingSecurityScopedResource()
        defer { if lent { picked.stopAccessingSecurityScopedResource() } }
        var file = picked
        if picked.hasDirectoryPath {
            let found = FileManager.default.enumerator(at: picked, includingPropertiesForKeys: nil)?
                .compactMap { $0 as? URL }.first { $0.pathExtension.lowercased() == "urdf" }
            guard let found else { document.explain("No .urdf file in that folder."); return }
            file = found
        }
        let (c, p) = RobotFile.importURDF(file.path)
        let answer = await document.run(c, p, undo: undo)
        if let notes = RobotFile.imported(answer) { document.explain(notes) }
        await reload()
    }

    private func export(_ kind: RobotFile) async {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("\(name) \(kind.rawValue)", isDirectory: true)
        try? FileManager.default.removeItem(at: folder)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let (c, p) = kind.export(name: name, in: folder)
        if await document.query(c, p) != nil { share(folder) } else { document.explain("The robot could not be written as \(kind.rawValue).") }
    }
}

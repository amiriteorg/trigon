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
    var fit: () -> Void = {}
    var close: () -> Void = {}
    @State private var joints: [RobotJoint] = []
    @State private var dragging: [String: Double] = [:]
    @State private var seconds = 2.0
    @State private var gravity = true
    @State private var motion: RobotMotion = .auto
    @State private var servo: RobotServo = .sts3215
    @State private var building = false
    @State private var auditing = false
    @State private var audit: RobotAudit?
    @State private var importing = false
    /// The run's playback: posing the robot frame by frame, and stopping cleanly.
    @StateObject private var player: RobotPlayer

    init(document: TrigonDocument, undo: UndoManager?, name: String, share: @escaping (URL) -> Void, fit: @escaping () -> Void = {}, close: @escaping () -> Void = {}) {
        self.document = document
        self.undo = undo
        self.name = name
        self.share = share
        self.fit = fit
        self.close = close
        _player = StateObject(wrappedValue: RobotPlayer(pose: { [weak document] in await document?.poseRobot($0) },
                                                        rest: { [weak document] in await document?.rest() }))
    }

    private var running: Bool { player.running }
    private var run: RobotRun? { player.run }
    private var time: Double? { player.time }

    var body: some View {
        PanelPane(icon: "tg_ws_robot", title: "Robot", close: close, scrollable: true, maxScrollHeight: 460) {
            PanelSection("Starter Robots") { presetsSection }
            PanelSection("Simulate", divider: true) { simulateSection }
            PanelSection("Joints", divider: true) { jointsSection }
        } footer: {
            filesSection
        }
        .task(id: document.scene.revision) { await reload() }
        .onDisappear { stop(rest: true) }
        .fileImporter(isPresented: $importing, allowedContentTypes: [UTType(filenameExtension: "urdf") ?? .xml, .xml, .folder]) { result in
            if case let .success(url) = result { Task { await importRobot(url) } }
        }
    }

    // MARK: Starter Robots

    @ViewBuilder private var presetsSection: some View {
        VStack(alignment: .leading, spacing: Theme.Space.sm) {
            Picker("Servo", selection: $servo) {
                ForEach(RobotServo.allCases) { s in Text(s.title).tag(s) }
            }
            .labelsHidden().pickerStyle(.segmented)
            .disabled(running || building)
            HStack(spacing: Theme.Space.sm) {
                ForEach(RobotPreset.allCases) { preset in
                    Button { Task { await loadPreset(preset) } } label: {
                        VStack(alignment: .leading, spacing: Theme.Space.xxs) {
                            Text(preset.title).font(Theme.font(.body, weight: .semibold)).lineLimit(1)
                            Text(preset.detail).font(Theme.font(.caption)).foregroundStyle(Theme.dim).lineLimit(1)
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.horizontal, Theme.Space.sm).padding(.vertical, Theme.Space.sm)
                        .background(Theme.field, in: RoundedRectangle(cornerRadius: Theme.Radius.field))
                    }
                    .buttonStyle(.plain)
                    .disabled(running || building)
                }
            }
            Text(servo.spec).font(Theme.font(.caption)).foregroundStyle(Theme.dim).lineLimit(1)
        }
    }

    // MARK: Joints

    @ViewBuilder private var jointsSection: some View {
        if joints.isEmpty {
            EmptyHint(icon: "gearshape.2", title: "No robot joints yet", detail: "Load SO-101 or MicroDuck above, import a URDF below, or join components in Design.")
        } else if !RobotJoint.nonZero(joints).isEmpty {
            HStack {
                Text("\(joints.count) movable joints").font(Theme.font(.caption)).foregroundStyle(Theme.dim)
                Spacer()
                Button("Zero All") { Task { await zeroAllJoints() } }
                    .buttonStyle(.plain).font(Theme.font(.caption, weight: .semibold)).foregroundStyle(Theme.accent)
                    .disabled(running || building || auditing)
            }
        }
        ForEach(joints) { j in
            VStack(alignment: .leading, spacing: Theme.Space.xxs) {
                HStack {
                    Text(j.name).font(Theme.font(.body)).lineLimit(1)
                    Spacer()
                    Text(String(format: "%.1f %@", dragging[j.name] ?? j.value, j.unit)).font(Theme.font(.caption, monospacedDigits: true)).foregroundStyle(Theme.dim)
                }
                Slider(value: Binding(get: { dragging[j.name] ?? j.value }, set: { dragging[j.name] = $0 }), in: j.range) { editing in
                    // Driven once, when let go: one undo step.
                    guard !editing, let v = dragging[j.name] else { return }
                    audit = nil
                    let settled = stop(rest: true)
                    let (c, p) = j.drive(to: v)
                    Task { await settled.value; await document.run(c, p, undo: undo); dragging[j.name] = nil }
                }
                .tint(Theme.accent)
                .disabled(running || auditing)
            }
        }
    }

    // MARK: Simulate

    @ViewBuilder private var simulateSection: some View {
        HStack {
            Text("Motion").font(Theme.font(.body)).foregroundStyle(Theme.dim)
            Spacer()
            Picker("Motion", selection: $motion) {
                ForEach(RobotMotion.allCases) { m in Text(m.title).tag(m) }
            }
            .labelsHidden().pickerStyle(.menu).tint(Theme.accent)
        }
        Stepper(value: $seconds, in: 0.5...30, step: 0.5) { Text(String(format: "%.1f s", seconds)).font(Theme.font(.body)) }
        Toggle("Gravity", isOn: $gravity).font(Theme.font(.body)).tint(Theme.accent)
        HStack(spacing: Theme.Space.sm) {
            Button(running ? "Stop" : "Run") { if running { stop(rest: false) } else { start() } }
                .buttonStyle(.plain).font(Theme.font(.body, weight: .semibold))
                .padding(.horizontal, Theme.Space.panel).frame(height: 30).background(Theme.field, in: RoundedRectangle(cornerRadius: Theme.Radius.field))
                .disabled(joints.isEmpty || building || auditing)
            Button { Task { await checkClearance() } } label: {
                if auditing {
                    ProgressView().controlSize(.small)
                } else {
                    Text("Check Clearance").font(Theme.font(.body, weight: .semibold)).lineLimit(1)
                }
            }
            .buttonStyle(.plain)
            .padding(.horizontal, Theme.Space.md).frame(height: 30).background(Theme.field, in: RoundedRectangle(cornerRadius: Theme.Radius.field))
            .disabled(joints.isEmpty || running || building || auditing)
            if run != nil {
                Button("Reset") { stop(rest: true) }.buttonStyle(.plain).font(Theme.font(.body)).foregroundStyle(Theme.dim)
            }
            Spacer()
            if let time { Text(String(format: "t = %.2f s", time)).font(Theme.font(.caption, monospacedDigits: true)).foregroundStyle(Theme.dim) }
        }
        if let audit {
            HStack(alignment: .top, spacing: Theme.Space.sm) {
                Image(systemName: audit.clear ? "checkmark.circle" : "exclamationmark.triangle")
                    .font(Theme.font(.body, weight: .semibold))
                    .foregroundStyle(audit.clear ? Theme.ok : Theme.danger)
                VStack(alignment: .leading, spacing: Theme.Space.xxs) {
                    Text(audit.headline)
                        .font(Theme.font(.caption, weight: .semibold, monospacedDigits: true))
                        .foregroundStyle(audit.clear ? Theme.text : Theme.danger)
                    if let detail = audit.detail {
                        Text(detail).font(Theme.font(.caption, monospacedDigits: true)).foregroundStyle(Theme.dim)
                    }
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, Theme.Space.sm).padding(.vertical, Theme.Space.sm)
            .background(Theme.field, in: RoundedRectangle(cornerRadius: Theme.Radius.field))
        }
        if let run {
            if run.peakTorqueNm > 0 || run.peakPowerW > 0 {
                let margin = servo.torqueMargin(peakTorqueNm: run.peakTorqueNm)
                VStack(alignment: .leading, spacing: Theme.Space.xxs) {
                    Text(String(format: "Peak %.2f N·m · %.2f W", run.peakTorqueNm, run.peakPowerW))
                        .font(Theme.font(.caption, monospacedDigits: true)).foregroundStyle(Theme.dim)
                    Text(String(format: "%.0f%% rated · %.0f%% stall (%@)", margin.pctOfRated, margin.pctOfStall, servo.title))
                        .font(Theme.font(.caption, monospacedDigits: true))
                        .foregroundStyle(margin.withinRated ? Theme.dim : Theme.danger)
                    if let heaviest = run.heaviestJoint {
                        Text(String(format: "Heaviest: %@ (%.2f N·m)", heaviest.name, heaviest.peakTorqueNm))
                            .font(Theme.font(.caption, monospacedDigits: true)).foregroundStyle(Theme.dim)
                            .lineLimit(1)
                    }
                }
            }
            if run.impacts > 0 {
                Text("\(run.impacts) end-stop impact\(run.impacts == 1 ? "" : "s")").font(Theme.font(.caption)).foregroundStyle(Theme.dim)
            }
        }
    }

    // MARK: Files

    @ViewBuilder private var filesSection: some View {
        SectionCaption("Robot Files")
        Button { importing = true } label: { Label("Import URDF…", systemImage: "square.and.arrow.down").font(Theme.font(.body)) }
            .buttonStyle(.plain)
        Text("Pick the .urdf file, or its folder when it uses mesh files.").font(Theme.font(.caption)).foregroundStyle(Theme.dim)
        HStack(spacing: Theme.Space.lg) {
            ForEach(RobotFile.allCases) { kind in
                Button { Task { await export(kind) } } label: { Label(kind.rawValue, systemImage: "square.and.arrow.up").font(Theme.font(.body)) }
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

    /// Spawns a built-in starter robot (SO-101 or MicroDuck), fits the camera, and picks its showcase motion.
    private func loadPreset(_ preset: RobotPreset) async {
        building = true
        audit = nil
        defer { building = false }
        let settled = stop(rest: true)
        await settled.value
        let (c, p) = preset.build(servo: servo, clear: !document.scene.bodies.isEmpty)
        if await document.run(c, p, undo: undo) != nil {
            motion = preset.defaultMotion
            await reload()
            fit()
        }
    }

    /// Runs an exact 3D B-rep inter-link clearance sweep across the selected motion preset.
    private func checkClearance() async {
        auditing = true
        defer { auditing = false }
        let settled = stop(rest: true)
        await settled.value
        let (c, p) = RobotAudit.command(preset: motion, servo: servo, samples: 5)
        if let answer = await document.query(c, p) as? [String: Any] {
            audit = RobotAudit(answer)
        } else {
            document.explain("Could not audit clearance on this robot.")
        }
    }

    /// Drives every non-zero movable joint back to 0°/0 mm.
    private func zeroAllJoints() async {
        let dirty = RobotJoint.nonZero(joints)
        guard !dirty.isEmpty else { return }
        audit = nil
        let settled = stop(rest: true)
        await settled.value
        for j in dirty {
            let (c, p) = j.drive(to: 0)
            await document.run(c, p, undo: undo)
        }
        await reload()
    }

    /// Runs the simulation and plays it back in real time.
    private func start() {
        let (c, p) = RobotRun.command(seconds: seconds, frames: max(Int(seconds * 30), 1), gravity: gravity, preset: motion)
        player.play({ [document] in
            (await document.query(c, p) as? [String: Any]).map(RobotRun.init)
        }, failed: { [document] in
            document.explain("The robot could not be simulated: are its parts joined, and one grounded?")
        })
    }

    /// Stops the playback; with `rest`, the design goes back to where it was before the run
    /// (see `RobotPlayer.stop`).
    @discardableResult
    private func stop(rest: Bool) -> Task<Void, Never> { player.stop(rest: rest) }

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
        audit = nil
        let answer = await document.run(c, p, undo: undo)
        if let notes = RobotFile.imported(answer) { document.explain(notes) }
        await reload()
        fit()
    }

    private func export(_ kind: RobotFile) async {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("\(name) \(kind.rawValue)", isDirectory: true)
        try? FileManager.default.removeItem(at: folder)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let (c, p) = kind.export(name: name, in: folder)
        if await document.query(c, p) != nil { share(folder) } else { document.explain("The robot could not be written as \(kind.rawValue).") }
    }
}

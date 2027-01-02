import SwiftUI
import UniformTypeIdentifiers
import os

extension UTType {
    /// Trigon's document: the design with its materials and scenes.
    static let trigon = UTType(exportedAs: "ai.wckd.trigon.document")
    /// A SolidCraft design.
    static let solidcraft = UTType(importedAs: "io.solidcraft.design", conformingTo: .data)
}

/// One open design. The engine (an actor) holds it; the document keeps the latest saved bytes
/// ready, because SwiftUI asks for them synchronously when it saves.
@MainActor
final class TrigonDocument: ReferenceFileDocument {
    static var readableContentTypes: [UTType] { [.trigon, .solidcraft] }
    static var writableContentTypes: [UTType] { [.trigon] }

    let engine = Engine()
    /// The actual folder for relative assembly links, independent of temporary snapshots.
    var location: URL?
    @Published private(set) var scene = SceneSnapshot()
    @Published private(set) var timeline: [Feature] = []
    /// Every body, shown or hidden (the scene has only the shown ones).
    @Published private(set) var bodies: [BodyState] = []
    /// Materials, lighting and background for rendering.
    @Published private(set) var looks = Looks()
    /// The curves of the finished sketches that are shown, as world polylines.
    @Published private(set) var shownSketches: [ShownSketch] = []
    /// The Parameters table's rows.
    @Published private(set) var parameters: [Parameter] = []
    @Published private(set) var configurations = ConfigTable()
    /// The design's joints, by name (Drive Joint's menu).
    @Published private(set) var joints: [String] = []
    /// The design's placed components (the Browser's Components).
    @Published private(set) var occurrences: [Occurrence] = []
    @Published private(set) var sketch: SketchInfo?
    @Published private(set) var message: String?
    /// The file is being opened: the engine is reading it and building its model (a design
    /// saved by an older engine rebuilds its whole timeline, which can take a while).
    @Published private(set) var opening = false
    /// False when the file could not be opened: it is kept as it was, and nothing done in the
    /// window is saved to it (the title bar says so).
    @Published private(set) var savesChanges = true
    /// What the file held, until the window opens it; and the bytes the next save writes.
    /// SwiftUI reads and saves documents off the main thread, so these two live behind a lock.
    private struct Files { var pending: (data: Data, ext: String)?; var save = SaveGuard() }
    private nonisolated let files = OSAllocatedUnfairLock(initialState: Files())

    nonisolated init() {}

    nonisolated init(configuration: ReadConfiguration) throws {
        guard let data = configuration.file.regularFileContents else { throw CocoaError(.fileReadCorruptFile) }
        let ext = configuration.contentType.conforms(to: .trigon) ? "trigon" : "solidcraft"
        files.withLock { $0.pending = (data, ext) }
    }

    nonisolated func snapshot(contentType: UTType) throws -> Data {
        files.withLock { $0.save.bytes }
    }

    nonisolated func fileWrapper(snapshot: Data, configuration: WriteConfiguration) throws -> FileWrapper {
        FileWrapper(regularFileWithContents: snapshot)
    }

    private static func temporary(_ ext: String) -> URL {
        FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString).appendingPathExtension(ext)
    }

    /// Opens what the file held (once, when the window appears).
    func load() async {
        // A new design is saved empty before anything is made in it, and iPadOS reopens that
        // empty file: nothing to open, so it starts blank.
        if let (data, ext) = files.withLock({ f in defer { f.pending = nil }; return f.pending }), !data.isEmpty {
            let url = Self.temporary(ext)
            opening = true
            do {
                try data.write(to: url)
                try await engine.open(url, location: location)
            } catch {
                // Nothing is saved over a file that would not open: it stays as it was.
                files.withLock { $0.save.openFailed(data) }
                savesChanges = false
                // The engine's reason names temporary paths and formats: for the log, not the user.
                Logger(subsystem: "org.amirite.trigon", category: "open").error("open failed: \(error.localizedDescription, privacy: .public)")
                message = "This file couldn't be opened: it isn't a Trigon design, or it is damaged. It is left as it was, and nothing done here is saved to it."
            }
            try? FileManager.default.removeItem(at: url)
            let failed = message
            await refresh()
            if let failed { message = failed }
            opening = false
            return
        }
        await refresh()
    }

    /// Runs a command, then shows the result and keeps the bytes for the next save. Returns
    /// what the engine said (the ids a sketch shape created), nil when it failed. A change is
    /// one step on the system's undo stack (⌘Z, the Edit menu, three-finger undo).
    /// Shows a line of guidance where errors show, until the next command.
    func explain(_ text: String) { message = text }

    /// Asks the engine something that changes nothing (no undo step, no message on failure).
    func query(_ command: String, _ params: [String: Any] = [:]) async -> Any? {
        try? await engine.execute(command, params)
    }

    /// Takes the message away (tapped, timed out, or the next thing done).
    func dismissMessage() { message = nil }

    @discardableResult
    func run(_ command: String, _ params: [String: Any] = [:], undo: UndoManager? = nil) async -> Any? {
        var answer: Any?
        do {
            let (said, recorded) = try await engine.executeRecording(command, params)
            answer = said
            message = nil
            // Only a command the engine recorded is a step here (showing a view is none), so
            // Undo never steps the engine back past something else.
            if let undo, recorded { registerUndo(undo, name: Self.actionName(command)) }
        } catch {
            message = error.localizedDescription
        }
        await refresh()
        return answer
    }

    /// Writes the design to a file (`file.export`), which changes nothing in it: no undo step.
    /// Returns the file, or nil (and says why) when it failed.
    func export(_ command: String, _ params: [String: Any]) async -> URL? {
        do {
            let said = try await engine.execute(command, params)
            let file = (params["path"] as? String).map(URL.init(fileURLWithPath:))
            message = Interchange.incomplete(said, in: file)
            if message != nil, let file { try? FileManager.default.removeItem(at: file) }
            return message == nil ? file : nil
        } catch {
            message = error.localizedDescription
            return nil
        }
    }

    /// Shows or hides (`browser.visibility`). The engine keeps it out of its history, so the undo
    /// step here sets it back; it is also the change that tells the system to save the design.
    func setVisibility(_ params: [String: Any], undo: UndoManager?) async {
        guard let visible = params["visible"] as? Bool else { return }
        // Registered first, so the redraw after the change sees Undo available.
        if let undo {
            var back = params
            back["visible"] = !visible
            undo.registerUndo(withTarget: self) { doc in
                Task { @MainActor in await doc.setVisibility(back, undo: undo) }
            }
            undo.setActionName(visible ? "Show" : "Hide")
        }
        await run("browser.visibility", params)
    }

    /// Changes the looks (a material on a body, the lighting): one undo step, which also tells
    /// the system to save them with the design.
    func setLook(_ change: [String: Any], undo: UndoManager?, name: String = "Appearance") async {
        let back = looks.inverse(of: change)
        // Registered before the design is read again, so the redraw sees Undo available.
        if await changeLooks(change), let undo, let back {
            UndoStep.register(on: undo, target: self, name: name, undo: back, redo: change) { [weak self] c in
                Task { @MainActor in
                    guard let self else { return }
                    _ = await self.changeLooks(c)
                    await self.refresh()
                }
            }
        }
        await refresh()
    }

    /// Imports an HDR environment (`.hdr` or `.exr`) from Files into the active scene, registering
    /// one undo step keyed by the environment's content id so temporary files can be cleaned up.
    func setCustomEnvironment(from picked: URL, undo: UndoManager?) async {
        let lent = picked.startAccessingSecurityScopedResource()
        defer { if lent { picked.stopAccessingSecurityScopedResource() } }
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("hdr-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: folder) }
        let prepared: (url: URL, name: String)
        do {
            prepared = try HDREnvironmentImport.prepareHDR(from: picked, into: folder)
        } catch {
            message = error.localizedDescription
            return
        }
        let change: [String: Any] = ["scene": ["custom_environment": ["name": prepared.name, "path": prepared.url.path]]]
        let back = looks.inverse(of: change)
        if await changeLooks(change), let undo, let back, let newID = looks.scene.customEnvironment?.id {
            let redo: [String: Any] = ["scene": ["custom_environment": ["id": newID]]]
            UndoStep.register(on: undo, target: self, name: "Lighting", undo: back, redo: redo) { [weak self] c in
                Task { @MainActor in
                    guard let self else { return }
                    _ = await self.changeLooks(c)
                    await self.refresh()
                }
            }
        }
        await refresh()
    }

    /// Shows the design's lengths in `unit` (saved with it), one undo step. The design itself
    /// stays in millimetres.
    func setUnits(_ unit: LengthUnit, undo: UndoManager?) async {
        let before = units
        guard unit != before, await run("trigon.units", ["units": unit.symbol]) != nil else { return }
        if let undo {
            UndoStep.register(on: undo, target: self, name: "Units", undo: ["units": before.symbol], redo: ["units": unit.symbol]) { [weak self] c in
                Task { @MainActor in _ = await self?.run("trigon.units", c) }
            }
        }
    }

    /// Changes the looks in the engine; false (and says why) when refused.
    private func changeLooks(_ change: [String: Any]) async -> Bool {
        do {
            looks = try await engine.setLook(change)
            message = nil
            return true
        } catch {
            message = error.localizedDescription
            return false
        }
    }

    /// Runs a stress study and shows its result on the body. Not an undo step: it changes
    /// nothing in the design.
    func simulate(_ study: [String: Any]) async throws -> [String: Any] {
        let answer = try await engine.simulate(study)
        scene = await engine.scene().dressed(looks.faceLooks)
        return answer
    }

    /// Finds a body's natural frequencies (`trigon.modes`) and shows the first mode's movement.
    /// Not an undo step: it changes nothing in the design.
    func modes(_ study: [String: Any]) async throws -> [String: Any] {
        let answer = try await engine.execute("trigon.modes", study) as? [String: Any] ?? [:]
        scene = await engine.scene().dressed(looks.faceLooks)
        return answer
    }

    /// Runs a steady heat study (`trigon.heat`) and shows the temperatures. Not an undo step.
    func heat(_ study: [String: Any]) async throws -> [String: Any] {
        let answer = try await engine.execute("trigon.heat", study) as? [String: Any] ?? [:]
        scene = await engine.scene().dressed(looks.faceLooks)
        return answer
    }

    /// Runs a buckling study (`trigon.buckling`) and shows the first buckled shape. Not an undo
    /// step.
    func buckling(_ study: [String: Any]) async throws -> [String: Any] {
        let answer = try await engine.execute("trigon.buckling", study) as? [String: Any] ?? [:]
        scene = await engine.scene().dressed(looks.faceLooks)
        return answer
    }

    /// Shows mode `i` (0 the lowest) of the last natural-frequency study.
    func showMode(_ i: Int) async {
        _ = try? await engine.execute("trigon.show_mode", ["mode": i])
        scene = await engine.scene().dressed(looks.faceLooks)
    }

    /// Runs the wind tunnel on a body and shows its surface pressure. Not an undo step: it
    /// changes nothing in the design.
    func windTunnel(_ run: [String: Any]) async throws -> [String: Any] {
        let answer = try await engine.execute("trigon.wind_tunnel", run) as? [String: Any] ?? [:]
        scene = await engine.scene().dressed(looks.faceLooks)
        return answer
    }

    /// Shows the curvature map at `radius` mm, or hides it (nil).
    func curvatureMap(_ radius: Double?) async {
        _ = try? await engine.execute("trigon.curvature_map", ["radius": radius.map { $0 as Any } ?? NSNull()])
        scene = await engine.scene().dressed(looks.faceLooks)
    }

    /// What the viewport shows of the last study (`stress`, `displacement`, nil for none).
    func setSimField(_ field: String?) async {
        await engine.setSimField(field)
        scene = await engine.scene().dressed(looks.faceLooks)
    }

    /// One live frame of dragging a sketch point or curve: solves the sketch in place with no
    /// intermediate undo step and returns the updated sketch inline.
    func dragSketch(_ params: [String: Any]) async -> (at: SIMD2<Double>?, reached: Double, sketch: SketchInfo?) {
        guard !Task.isCancelled,
              let reply = try? await engine.execute("trigon.sketch_drag", params) as? [String: Any],
              !Task.isCancelled else {
            return (nil, 0, nil)
        }
        let at: SIMD2<Double>? = (reply["at"] as? [NSNumber]).flatMap { $0.count == 2 ? SIMD2($0[0].doubleValue, $0[1].doubleValue) : nil }
        let reached = (reply["reached"] as? NSNumber)?.doubleValue ?? 1.0
        let updated = (reply["sketch"] as? [String: Any]).flatMap(SketchInfo.init)
        if let updated { sketch = updated }
        return (at, reached, updated)
    }

    /// Finishes a live sketch drag, committing it as a single undo step and refreshing the model.
    func endSketchDrag(_ params: [String: Any], undo: UndoManager?) async {
        do {
            let (_, recorded) = try await engine.executeRecording("trigon.sketch_drag_end", params)
            message = nil
            if let undo, recorded { registerUndo(undo, name: "Drag Sketch Geometry") }
        } catch {
            message = error.localizedDescription
        }
        await refresh()
    }

    /// Cancels a live sketch drag and restores the sketch to its pre-drag state.
    func cancelSketchDrag() async {
        if let reply = try? await engine.execute("trigon.sketch_drag_cancel", [:]) as? [String: Any],
           let restored = (reply["sketch"] as? [String: Any]).flatMap(SketchInfo.init) {
            sketch = restored
        } else {
            await refresh()
        }
    }

    /// The Edit menu's name for a command's step: "Undo Extrude", "Undo Line".
    static func actionName(_ command: String) -> String {
        if command == "trigon.sketch_drag_end" || command == "sketch.drag" { return "Drag Sketch Geometry" }
        let last = command.split(separator: ".").last.map(String.init) ?? command
        return last.replacingOccurrences(of: "_", with: " ").capitalized
    }

    /// The engine keeps the history; the undo manager keeps the order. Each handler registers
    /// its opposite at once (as UndoManager wants, inside the undo or redo), then has the
    /// engine step back or forward.
    private func registerUndo(_ undo: UndoManager, name: String) {
        undo.registerUndo(withTarget: self) { doc in
            doc.registerRedo(undo, name: name)
            Task { await doc.step("edit.undo") }
        }
        undo.setActionName(name)
    }

    private func registerRedo(_ undo: UndoManager, name: String) {
        undo.registerUndo(withTarget: self) { doc in
            doc.registerUndo(undo, name: name)
            Task { await doc.step("edit.redo") }
        }
        undo.setActionName(name)
    }

    /// Saves the Animation workspace's motion study for a clip of `steps` (one undo step), when
    /// it differs from what the design has. False when it could not.
    func saveMotion(_ m: MotionSetup, steps: Int, undo: UndoManager?) async -> Bool {
        let existing = MotionSetup.exists(in: try? await engine.execute("motion.list"))
        guard let (command, params) = m.command(steps: steps, existing: existing) else { return false }
        await run(command, params, undo: undo)
        return message == nil
    }

    /// The motion study at `step`, shown: only the scene is read again, and nothing is saved or
    /// put on the undo stack (`rest` puts the design back).
    func pose(_ step: Int) async {
        do {
            try await engine.execute("trigon.motion_pose", ["study": MotionSetup.study, "step": step])
            scene = await engine.scene().dressed(looks.faceLooks)
        } catch {
            message = error.localizedDescription
        }
    }

    /// The robot at a frame of a dynamic run (no undo step; `rest` puts the design back).
    func poseRobot(_ frame: RobotRun.Frame) async {
        do {
            let (c, p) = RobotRun.pose(frame)
            try await engine.execute(c, p)
            scene = await engine.scene().dressed(looks.faceLooks)
        } catch {
            message = error.localizedDescription
        }
    }

    /// The design as it was before the first pose (or preview).
    func rest() async {
        previewing = false
        _ = try? await engine.execute("trigon.motion_rest")
        await refresh()
    }

    /// The construction planes, axes and points, to draw.
    @Published private(set) var construction: [ConstructionItem] = []
    /// The units lengths are shown and typed in (the design stays in mm); also the app-wide
    /// default, so every readout follows the open design.
    @Published private(set) var units: LengthUnit = .mm { didSet { LengthUnit.shown = units } }
    /// What each undo and redo step is, latest first (the engine's names: "Fillet", "Box").
    @Published private(set) var undoLabels: [String] = []
    @Published private(set) var redoLabels: [String] = []

    /// A dialog's result is on show (not yet done): see `preview`.
    @Published private(set) var previewing = false

    /// Shows what `command` would make, before OK: no undo step, nothing saved; the next
    /// preview replaces it, `rest` takes it away, running the command does it for real. False
    /// (and the design as it was) when the command would fail with these values.
    @discardableResult
    func preview(_ command: String, _ params: [String: Any]) async -> Bool {
        do {
            try await engine.execute("trigon.preview", ["command": command, "params": params])
            previewing = true
            previewProblem = nil
        } catch {
            previewing = false
            previewProblem = EngineMessage.friendly(error.localizedDescription)
        }
        scene = await engine.scene().dressed(looks.faceLooks)
        return previewing
    }

    /// Why the dialog's values cannot make its feature, as its preview found; nil when they can
    /// (or nothing was previewed).
    @Published var previewProblem: String?

    private func step(_ command: String) async {
        do {
            try await engine.execute(command)
            message = nil
        } catch {
            message = error.localizedDescription
        }
        await refresh()
    }

    private func refresh() async {
        looks = await engine.looks()
        scene = await engine.scene().dressed(looks.faceLooks)
        timeline = await engine.timeline()
        bodies = await engine.bodies()
        shownSketches = await engine.shownSketches()
        parameters = await engine.parameters()
        configurations = await engine.configurations()
        joints = await engine.joints()
        occurrences = await engine.occurrences()
        sketch = await engine.sketch()
        construction = ConstructionItem.list(try? await engine.execute("trigon.construction"))
        units = LengthUnit(engine: ((try? await engine.execute("trigon.units")) as? [String: Any])?["units"] as? String)
        if let h = (try? await engine.execute("trigon.history")) as? [String: Any] {
            undoLabels = h["undo_labels"] as? [String] ?? []
            redoLabels = h["redo_labels"] as? [String] ?? []
        }
        let url = Self.temporary("trigon")
        do {
            _ = try await engine.save(url, location: location)
            let data = try Data(contentsOf: url)
            files.withLock { $0.save.engineSaved(data) }
        } catch {
            // The file keeps its last good version; say so rather than lose the change quietly.
            message = "This change can't be saved yet: \(error.localizedDescription)"
        }
        try? FileManager.default.removeItem(at: url)
    }
}

extension TrigonDocument {
    /// Keep the user's original URL and its access grant through the asynchronous engine read.
    func linkDesign(_ source: URL, placement: AssemblyPlacement, replacing: Int? = nil, occurrence: Int? = nil, undo: UndoManager?) async {
        guard let (command, params) = placement.command(source, units: units, replacing: replacing, occurrence: occurrence) else {
            explain("Choose a Trigon or SolidCraft design and enter three valid offsets.")
            return
        }
        let granted = source.startAccessingSecurityScopedResource()
        defer { if granted { source.stopAccessingSecurityScopedResource() } }
        if let location, location.resolvingSymlinksInPath() == source.resolvingSymlinksInPath() {
            explain("A design cannot contain itself.")
            return
        }
        let answer = await run(command, params, undo: undo)
        if let warning = AssemblySource.linkWarnings(answer) { explain(warning) }
    }
}

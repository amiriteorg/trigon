import Foundation

/// One undoable change whose undo and redo are changes of their own (the looks: a material,
/// the lighting).
enum UndoStep {
    /// Registers `undo` as the step's undo on `manager`: run, it registers `redo` as its own
    /// opposite and applies `undo` (`apply` may start the work in a task of its own).
    @MainActor static func register(on manager: UndoManager, target: AnyObject, name: String,
                                    undo: [String: Any], redo: [String: Any], apply: @escaping ([String: Any]) -> Void) {
        manager.registerUndo(withTarget: target) { t in
            // The opposite is registered here, while the undo (or redo) runs: registered later,
            // from a task, UndoManager takes it for a new change and Redo is lost.
            MainActor.assumeIsolated {
                register(on: manager, target: t, name: name, undo: redo, redo: undo, apply: apply)
                apply(undo)
            }
        }
        manager.setActionName(name)
    }
}

/// What the Undo and Redo buttons' menus list: each step by name, latest first, the first one
/// step, each after it back to before that step (so many steps); the latest ten.
enum UndoMenu {
    static func items(_ labels: [String], verb: String) -> [(title: String, steps: Int)] {
        labels.prefix(10).enumerated().map { i, label in
            (i == 0 ? "\(verb) \(label)" : "\(verb) \(label) (\(i + 1) steps)", i + 1)
        }
    }
}

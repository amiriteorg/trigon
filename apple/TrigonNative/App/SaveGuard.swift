import Foundation

/// What the next save writes. A file that could not be opened keeps its own bytes: the engine
/// then holds an empty design, and saving that would overwrite the user's work with nothing.
struct SaveGuard {
    private(set) var bytes = Data()
    /// False once an open failed: what is done in the window is not saved over the file.
    private(set) var savesChanges = true

    /// The file could not be opened: every save writes `original` back.
    mutating func openFailed(_ original: Data) {
        bytes = original
        savesChanges = false
    }

    /// The engine wrote the design: the next save writes it, unless the open failed.
    mutating func engineSaved(_ data: Data) {
        if savesChanges { bytes = data }
    }
}

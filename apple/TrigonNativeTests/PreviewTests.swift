import XCTest

/// A dialog's result is previewed live only for commands that shape the model: never one that
/// reads or writes files, enters a sketch or changes what the app is doing.
final class PreviewTests: XCTestCase {
    func testOnlyModellingCommandsPreview() {
        for c in ["solid.extrude", "solid.fillet", "solid.box", "solid.shell", "surface.loft", "sheet.flange", "plastic.boss",
                  "construct.plane.offset", "solid.pattern.circular", "trigon.decal"] where c != "trigon.decal" {
            XCTAssertTrue(CommandPreview.previews(c), c)
        }
        for c in ["file.insert_step", "file.export", "sketch.create", "trigon.sketch_on_face", "trigon.import_urdf",
                  "trigon.decal", "edit.undo", "trigon.preview", "joint.as_built"] {
            XCTAssertFalse(CommandPreview.previews(c), c)
        }
    }
}

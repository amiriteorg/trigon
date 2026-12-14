import XCTest
import simd

/// What selecting does: the filter decides what a tap can take, a selection holds each thing
/// once, extending toggles, and a dialog's body field takes a whole body.
final class SelectionTests: XCTestCase {
    private func window(_ cells: [(Int, Int, UInt32)]) -> PickWindow {
        var ids = [UInt32](repeating: 0, count: 41 * 41)
        for (x, y, id) in cells { ids[y * 41 + x] = id }
        return PickWindow(width: 41, height: 41, centre: (20, 20), ids: ids, depths: [Float](repeating: 100, count: 41 * 41))
    }

    /// The Faces filter takes the face even right on an edge; the Edges filter takes an edge
    /// near the finger even inside a face, and nothing where there is no edge.
    func testTheFilterDecidesWhatATapTakes() {
        let face: UInt32 = (1 << 30) | 7, edge: UInt32 = (2 << 30) | 3
        let onEdge = window([(20, 20, face), (21, 20, edge)])
        XCTAssertEqual(onEdge.best(edgeTight: 6, edgeRadius: 14, radius: 22)?.kind, .edge, "Auto: the edge it is on")
        XCTAssertEqual(onEdge.best(edgeTight: 6, edgeRadius: 14, radius: 22, kinds: SelectionFilter.face.kinds)?.kind, .face)
        let insideFace = window([(20, 20, face), (30, 20, edge)])
        XCTAssertEqual(insideFace.best(edgeTight: 6, edgeRadius: 14, radius: 22, kinds: SelectionFilter.edge.kinds)?.kind, .edge)
        XCTAssertNil(window([(20, 20, face)]).best(edgeTight: 6, edgeRadius: 14, radius: 22, kinds: SelectionFilter.edge.kinds))
    }

    /// A body pick is the body's own: it is not any of its faces, its id has every index bit set
    /// (so no face or edge id equals it), and a face's whole body is that body.
    func testABodyPickIsItsOwnThing() {
        let face = Pick(kind: .face, body: 2, index: 5, point: SIMD3(1, 2, 3))
        let body = face.wholeBody
        XCTAssertEqual(body.kind, .body)
        XCTAssertEqual(body.body, 2)
        XCTAssertEqual(body.index, Pick.wholeBody)
        XCTAssertFalse(body.same(as: face))
        XCTAssertTrue(body.same(as: Pick.body(2, at: SIMD3(9, 9, 9))), "wherever on it")
    }

    /// Selecting replaces; extending adds, and takes out what is in already; nothing clears
    /// unless extending; the selection lists each thing once.
    func testSelectingReplacesAndExtendingToggles() {
        let a = Pick(kind: .face, body: 0, index: 1, point: .zero)
        let b = Pick(kind: .edge, body: 0, index: 4, point: .zero)
        var s = Selection.picking(a, in: [], extend: false)
        s = Selection.picking(b, in: s, extend: false)
        XCTAssertEqual(s.map(\.index), [4], "a plain pick replaces")
        s = Selection.picking(a, in: s, extend: true)
        XCTAssertEqual(s.map(\.index), [4, 1])
        s = Selection.picking(Pick(kind: .face, body: 0, index: 1, point: SIMD3(5, 5, 5)), in: s, extend: true)
        XCTAssertEqual(s.map(\.index), [4], "the same face again comes out, wherever on it")
        s = Selection.picking(nil, in: s, extend: true)
        XCTAssertEqual(s.count, 1, "empty space while extending keeps the selection")
        s = Selection.picking(.body(3), in: s, extend: true)
        XCTAssertEqual(s.last?.kind, .body)
        s = Selection.picking(.body(3), in: s, extend: true)
        XCTAssertEqual(s.count, 1, "the body again comes out")
        XCTAssertTrue(Selection.picking(nil, in: s, extend: false).isEmpty, "empty space clears")
    }

    /// A body field takes a whole body from the Browser or the Body filter, as it takes a face
    /// or edge of one; a face field doesn't.
    func testABodyFieldTakesAWholeBody() {
        let body = Pick.body(1)
        XCTAssertTrue(WindStudy().takes(body))
        let face = Pick(kind: .face, body: 1, index: 0, point: .zero)
        XCTAssertFalse(StressStudy().takes(body))
        XCTAssertTrue(StressStudy().takes(face))
    }
}

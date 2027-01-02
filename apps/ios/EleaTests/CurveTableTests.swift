import CoreGraphics
import EleaEngine
import Testing

@testable import Elea

/// Two points of the screen for each step of a value.
private let size = CGSize(width: 2 * 255 + 24, height: 255 + 24)

struct CurvePlaceTests {
    private let place = CurvePlace(size: size)
    private let points = [CurvePoint(from: 0, to: 0), CurvePoint(from: 100, to: 150), CurvePoint(from: 255, to: 255)]

    @Test func `dark is at the left and at the bottom, and a place leads back to its point`() {
        #expect(points.map(place.of) == [CGPoint(x: 12, y: 267), CGPoint(x: 212, y: 117), CGPoint(x: 522, y: 12)])
        #expect(place.point(at: CGPoint(x: 212, y: 117)) == points[1])
    }

    @Test func `a finger takes the closest point, unless it is far from all`() {
        #expect(place.nearest(of: points, to: CGPoint(x: 217, y: 122), within: 20) == 1)
        #expect(place.nearest(of: points, to: CGPoint(x: 534, y: 0), within: 20) == 2)
        #expect(place.nearest(of: points, to: CGPoint(x: 300, y: 200), within: 20) == nil)
        #expect(place.nearest(of: [], to: .zero, within: 20) == nil)
    }

    @Test func `a stop is felt once on each side`() {
        let at = CurvePoint(from: 100, to: 255)
        let above = CurveStop(of: CurvePoint(from: 100.4, to: 270), at: at)
        #expect(above.isNew(since: CurveStop()) && !above.isNew(since: above))
        let corner = CurveStop(of: CurvePoint(from: 90, to: 270), at: at)
        #expect(corner.isNew(since: above) && !above.isNew(since: corner))
        #expect(!CurveStop(of: at, at: at).isNew(since: corner))
    }
}

@MainActor
struct CurveTableTests {
    private let editor = FakeEditor()
    private let desk: EditDesk
    private let table: CurveTable
    /// Where nothing is but the area.
    private let free = CGPoint(x: 212, y: 67)

    init() throws {
        desk = EditDesk(editor, session: Session(device: "") { _ in throw Problem.Unreachable }, developer: try Developer(), side: 2)
        table = CurveTable(desk)
        table.size = size
    }

    private var inner: [CurvePoint] { table.curve.points.dropFirst().dropLast() }

    private func tap(_ place: CGPoint, at time: Double) {
        table.press(at: place, time: time)
        table.release(time: time + 0.05)
    }

    @Test func `a tap sets a point, and the next one on it takes it away as if there had been none`() {
        let before = table.curve
        tap(free, at: 1)
        #expect(inner == [CurvePoint(from: 100, to: 200)] && table.current == 1 && table.ticks == 1 && editor.now.drags == 1)
        #expect(desk.changedSections == [.curves])
        tap(free, at: 1.2)
        #expect(table.curve == before && table.current == 0 && table.ticks == 2)
        #expect(editor.now.reshapes == ["back"] && desk.changedSections.isEmpty)
    }

    @Test func `two taps take away a point that was there`() {
        tap(free, at: 1)
        tap(free, at: 2)
        #expect(inner.count == 1, "the first one was long ago")
        tap(free, at: 2.2)
        #expect(inner.isEmpty && editor.now.reshapes.isEmpty)
    }

    @Test func `the ends stay, and a tap elsewhere is none of the two`() {
        for time in [1, 1.1] { tap(CGPoint(x: 12, y: 267), at: time) }
        #expect(table.curve.points.count == 2 && table.ticks == 0)
        tap(free, at: 2)
        tap(CGPoint(x: 400, y: 200), at: 2.1)
        #expect(inner.count == 2)
    }

    @Test func `a finger drags a point by the way it goes, and that is no tap`() {
        tap(free, at: 1)
        table.press(at: CGPoint(x: 222, y: 72), time: 2)
        table.move(to: CGPoint(x: 226, y: 72))
        #expect(inner == [CurvePoint(from: 100, to: 200)], "it has not gone far enough")
        table.move(to: CGPoint(x: 242, y: 92))
        #expect(inner == [CurvePoint(from: 110, to: 180)])
        table.release(time: 2.1)
        tap(CGPoint(x: 232, y: 87), at: 2.2)
        #expect(inner.count == 1)
    }

    @Test func `a point that goes no further is felt once`() {
        table.press(at: CGPoint(x: 12, y: 267), time: 1)
        for y in [280, 290, 300] { table.move(to: CGPoint(x: 12, y: CGFloat(y))) }
        #expect(table.ticks == 1)
        table.move(to: CGPoint(x: 12, y: 250))
        table.move(to: CGPoint(x: 12, y: 290))
        #expect(table.ticks == 2)
    }

    @Test func `what somebody undoes below a finger is not bent on`() {
        table.press(at: free, time: 1)
        editor.change { $0.curves = [:] }
        desk.undo()
        table.move(to: CGPoint(x: 300, y: 100))
        #expect(inner.isEmpty)
        table.release(time: 2)
    }

    @Test func `beside a list the line holds a finger as well, in one only the points`() {
        let onLine = CGPoint(x: 267, y: 139)
        #expect(table.holds(at: onLine) && !table.holds(at: free))
        table.isInList = true
        #expect(!table.holds(at: onLine) && table.holds(at: CGPoint(x: 20, y: 260)))
    }

    @Test func `each channel has its own points, and the buttons are about the chosen one`() {
        table.split()
        #expect(table.current == 1 && table.canRemove)
        table.channel = .red
        #expect(inner.isEmpty && table.current == 0 && !table.canRemove)
        table.step(0, up: 1)
        #expect(table.curve.points[0] == CurvePoint(from: 0, to: 5))
        table.channel = .all
        table.remove(1)
        #expect(inner.isEmpty && table.current == 0)
    }
}

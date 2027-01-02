import CoreGraphics
import EleaEngine
import Testing

@testable import Elea

struct MaskShapeTests {
    /// 400 by 200 points at 100, 50.
    private let place = CGRect(x: 100, y: 50, width: 400, height: 200)

    private func shape(_ kind: MaskKind) throws -> MaskShape {
        MaskShape(try #require(FakeEditor.FakeMask(kind).outline(shape: 0)), in: place)
    }

    private func grip(_ shape: MaskShape, _ x: CGFloat, _ y: CGFloat) -> MaskGrip? { shape.held(at: CGPoint(x: x, y: y))?.grip }

    @Test func `a finger takes the closest handle within its reach`() throws {
        let circle = try shape(.circle)
        #expect(circle.handles.map(\.grip) == [.middle, .left, .right, .bottom, .turn])
        #expect(circle.handles[0].point == CGPoint(x: 300, y: 150) && circle.handles[1].point == CGPoint(x: 200, y: 150))
        #expect(grip(circle, 300, 150) == .middle && grip(circle, 310, 170) == .middle)
        #expect(grip(circle, 300, 176) == .bottom, "closer to that than to the middle")
        #expect(grip(circle, 172, 150) == .left && grip(circle, 428, 150) == .right)
        #expect(grip(circle, 140, 150) == nil && grip(circle, 120, 60) == nil)
    }

    @Test func `the handle that turns a circle is beyond its top`() throws {
        let circle = try shape(.circle)
        #expect(circle.handles[4].point == CGPoint(x: 300, y: 68) && circle.stem == [CGPoint(x: 300, y: 100), CGPoint(x: 300, y: 68)])
        #expect(grip(circle, 300, 45) == .turn)
        #expect(try shape(.gradient).stem.isEmpty)
        let point = MaskPoint(x: 0.5, y: 0.5)
        let flat = MaskOutline(
            handles: [MaskHandle(grip: .middle, at: point), MaskHandle(grip: .turn, at: point)],
            lines: [],
            isClosed: true
        )
        #expect(MaskShape(flat, in: place).handles[1].point == CGPoint(x: 300, y: 150), "there is no way up")
    }

    @Test func `between the handles the edge of a circle is held where it is closest`() throws {
        let circle = try shape(.circle)
        // A little outside.
        let held = try #require(circle.held(at: CGPoint(x: 300 + 80, y: 150 + 40)))
        #expect(held.grip == .edge)
        let (across, down) = ((held.point.x - 300) / 100, (held.point.y - 150) / 50)
        #expect(abs(across * across + down * down - 1) < 0.01 && hypot(held.point.x - 380, held.point.y - 190) < 10)
        #expect(grip(circle, 355, 165) == nil, "the inner line is only to be seen")
    }

    @Test func `a gradient is held by its lines as far as they go`() throws {
        let gradient = try shape(.gradient)
        #expect(grip(gradient, 480, 148) == .middle && grip(gradient, 120, 90) == .from && grip(gradient, 120, 215) == .to)
        #expect(gradient.held(at: CGPoint(x: 480, y: 210))?.point == CGPoint(x: 300, y: 200), "by the handle on it")
        #expect(grip(gradient, 480, 125) == nil)
        let empty = MaskShape(MaskOutline(handles: [], lines: [], isClosed: false), in: place)
        #expect(empty.held(at: .zero) == nil)
    }

    @Test func `places beside the photo have their part as well`() {
        #expect(place.part(of: CGPoint(x: 0, y: 350)) == CGPoint(x: -0.25, y: 1.5))
        #expect(place.point(at: CGPoint(x: -0.25, y: 1.5)) == CGPoint(x: 0, y: 350))
    }
}

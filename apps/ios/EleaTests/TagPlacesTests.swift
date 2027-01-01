import CoreGraphics
import EleaEngine
import Testing

@testable import Elea

struct TagPlacesTests {
    private let bounds = CGRect(x: 0, y: 0, width: 1000, height: 800)
    private let tag = CGSize(width: 80, height: 24)

    private func box(_ x: CGFloat, _ y: CGFloat, _ width: CGFloat, _ height: CGFloat) -> CGRect {
        CGRect(x: x, y: y, width: width, height: height)
    }

    private func places(_ faces: [Tagged], in bounds: CGRect? = nil) -> [CGRect?] {
        TagPlaces.find(for: faces, in: bounds ?? self.bounds, gap: 6)
    }

    private func tagged(_ frame: CGRect, _ tag: CGSize? = nil, rank: Int = 0) -> Tagged {
        Tagged(frame: frame, tag: tag ?? self.tag, rank: rank)
    }

    @Test func `finds a place in the photo in the points it takes`() {
        let photo = box(-100, 50, 2000, 1000)
        #expect(Frame(left: 0.5, top: 0.25, width: 0.1, height: 0.2).on(photo) == box(900, 300, 200, 200))
    }

    @Test func `puts a tag under its face, or over one at the foot`() {
        #expect(places([tagged(box(400, 300, 100, 120))]) == [box(410, 426, 80, 24)])
        #expect(places([tagged(box(400, 680, 100, 120))]) == [box(410, 650, 80, 24)])
    }

    @Test(arguments: [
        CGRect(x: -60, y: 300, width: 70, height: 90), CGRect(x: 980, y: 300, width: 70, height: 90),
        CGRect(x: 0, y: 0, width: 40, height: 50), CGRect(x: 960, y: 750, width: 60, height: 90),
        CGRect(x: -500, y: -500, width: 2000, height: 1800),
    ])
    func `keeps a tag in the photo at its sides, and within a face that fills it`(frame: CGRect) throws {
        #expect(bounds.contains(try #require(places([tagged(frame)])[0])))
    }

    @Test func `makes way for other faces and tags`() throws {
        // The place under the upper face is taken by the lower one.
        let (upper, lower) = (box(400, 200, 100, 120), box(395, 322, 110, 120))
        let found = try places([tagged(upper), tagged(lower)]).map { try #require($0) }
        #expect(!found[0].intersects(found[1]))
        for (tag, face) in [(found[0], lower), (found[1], upper)] {
            let shared = tag.intersection(face)
            #expect(shared.isNull || shared.width * shared.height < 80 * 24 * 0.12)
        }
    }

    @Test func `lets those with a name come first where room is short`() {
        let narrow = box(0, 0, 120, 60)
        let wide = CGSize(width: 110, height: 24)
        let found = places([tagged(box(0, 0, 60, 30), wide, rank: 2), tagged(box(60, 0, 60, 30), wide)], in: narrow)
        #expect(found[0] == nil && found[1] != nil)
        #expect(places([tagged(box(0, 0, 60, 30), CGSize(width: 121, height: 24))], in: narrow) == [nil])
    }

    @Test func `covers no tag with another in a crowd, where most have one`() {
        let crowd = (0..<40).map { tagged(box(CGFloat($0 % 8) * 120 + 10, CGFloat($0 / 8) * 150 + 10, 70, 85)) }
        let found = places(crowd).compactMap(\.self)
        #expect(found.count > 30)
        for (index, one) in found.enumerated() { #expect(!found[(index + 1)...].contains(where: one.intersects)) }
    }
}

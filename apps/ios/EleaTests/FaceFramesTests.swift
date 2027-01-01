import CoreGraphics
import EleaEngine
import Testing

@testable import Elea

@MainActor
struct FaceFramesTests {
    private let frames = FaceFrames(photo: CGRect(x: 100, y: 100, width: 1100, height: 550))
    private let face = Frame(left: 0.4, top: 0.4, width: 0.2, height: 0.2)

    private func expect(
        _ frame: Frame?,
        _ left: Double,
        _ top: Double,
        _ width: Double,
        _ height: Double,
        at place: SourceLocation = #_sourceLocation
    ) {
        let parts = [(frame?.left, left), (frame?.top, top), (frame?.width, width), (frame?.height, height)]
        let isSame = parts.allSatisfy { part, expected in part.map { abs($0 - expected) < 1e-6 } ?? false }
        #expect(isSame, "\(String(describing: frame))", sourceLocation: place)
    }

    @Test func `puts a frame around a tap, moved into the photo at its edge`() {
        expect(frames.around(CGPoint(x: 650, y: 375)), 0.46, 0.4, 0.08, 0.2)
        expect(frames.around(CGPoint(x: 0, y: 900)), 0, 0.8, 0.08, 0.2)
    }

    @Test func `puts a smaller frame on a small photo`() {
        let small = FaceFrames(photo: CGRect(x: 0, y: 0, width: 88, height: 165))
        expect(small.around(CGPoint(x: 44, y: 82.5)), 1 / 3, 0.5 - 1 / 9, 1 / 3, 2 / 9)
    }

    @Test func `draws in any direction, no smaller than the corners need and no further than the photo`() {
        let (least, leastHigh) = (24.0 / 1100, 24.0 / 550)
        expect(frames.between(CGPoint(x: 430, y: 430), CGPoint(x: 210, y: 210)), 0.1, 0.2, 0.2, 0.4)
        expect(frames.between(CGPoint(x: 210, y: 210), CGPoint(x: 211, y: 211)), 0.1, 0.2, least, leastHigh)
        expect(frames.between(CGPoint(x: 650, y: 375), CGPoint(x: 5000, y: -5000)), 0.5, 0, 0.5, 0.5)
    }

    @Test func `moves with the finger up to the edge`() {
        expect(frames.dragged(face, by: .whole, CGSize(width: 110, height: 55)), 0.5, 0.5, 0.2, 0.2)
        expect(frames.dragged(face, by: .whole, CGSize(width: 1000, height: -1000)), 0.8, 0, 0.2, 0.2)
    }

    @Test func `moves a corner while the one across stays, and never past it`() {
        let (first, last) = (Grip.corner(atEnd: false, atFoot: false), Grip.corner(atEnd: true, atFoot: true))
        let (least, leastHigh) = (24.0 / 1100, 24.0 / 550)
        let far = CGSize(width: 2000, height: 2000)
        let back = CGSize(width: -2000, height: -2000)
        expect(frames.dragged(face, by: first, CGSize(width: -110, height: -110)), 0.3, 0.2, 0.3, 0.4)
        expect(frames.dragged(face, by: first, far), 0.6 - least, 0.6 - leastHigh, least, leastHigh)
        expect(frames.dragged(face, by: first, back), 0, 0, 0.6, 0.6)
        expect(frames.dragged(face, by: last, far), 0.4, 0.4, 0.6, 0.6)
        expect(frames.dragged(face, by: last, back), 0.4, 0.4, least, leastHigh)
        let upper = Grip.corner(atEnd: true, atFoot: false)
        expect(frames.dragged(face, by: upper, CGSize(width: 110, height: -110)), 0.4, 0.2, 0.3, 0.4)
    }

    @Test func `grows and shrinks around the middle`() {
        expect(frames.grown(face, by: 110), 0.35, 0.3, 0.3, 0.4)
        expect(frames.grown(face, by: 9000), 0, 0, 1, 1)
        #expect(abs(frames.grown(face, by: -9000).width - 24.0 / 1100) < 1e-6)
    }

    @Test func `takes the nearest corner, the frame by its middle, and nothing beside it`() {
        let frame = CGRect(x: 100, y: 100, width: 100, height: 100)
        #expect(Grip.at(CGPoint(x: 215, y: 90), of: frame, reach: 28) == .corner(atEnd: true, atFoot: false))
        #expect(Grip.at(CGPoint(x: 150, y: 140), of: frame, reach: 28) == .whole)
        #expect(Grip.at(CGPoint(x: 150, y: 240), of: frame, reach: 28) == nil)
        let small = CGRect(x: 100, y: 100, width: 20, height: 20)
        #expect(Grip.at(CGPoint(x: 110, y: 111), of: small, reach: 28) == .whole, "not a corner of a small one")
        #expect(Grip.at(CGPoint(x: 90, y: 130), of: small, reach: 28) == .corner(atEnd: false, atFoot: true))
    }

    @Test func `leads a finger from a first frame to one that fits`() {
        let spot = PhotoSpot()
        (spot.photo, spot.page) = (frames.photo, CGRect(x: 0, y: 0, width: 1300, height: 800))
        let framer = Framer(face: nil, in: PhotoFaces(geometry: "turned", takesFrames: true, faces: [.sample("ada")]), spot: spot)
        #expect(!framer.isDone && framer.geometry == "turned" && framer.others.count == 1)
        #expect(framer.grasp(at: CGPoint(x: 210, y: 210)))
        framer.drag(from: CGPoint(x: 210, y: 210), by: CGSize(width: 220, height: 220))
        expect(framer.frame, 0.1, 0.2, 0.2, 0.4)
        #expect(framer.isDone)

        #expect(!framer.grasp(at: CGPoint(x: 900, y: 500)), "a finger that missed a corner draws no other frame")
        #expect(framer.grasp(at: CGPoint(x: 320, y: 320)))
        framer.drag(from: CGPoint(x: 320, y: 320), by: CGSize(width: 110, height: 0))
        expect(framer.frame, 0.2, 0.2, 0.2, 0.4)
        framer.tap(at: CGPoint(x: 430, y: 320))
        expect(framer.frame, 0.2, 0.2, 0.2, 0.4)
        framer.tap(at: CGPoint(x: 650, y: 375))
        expect(framer.frame, 0.46, 0.4, 0.08, 0.2)
        framer.move(by: CGSize(width: 0, height: 9000))
        #expect(framer.isCovered(by: 200) && !framer.isCovered(by: 100))
    }

    @Test func `is not done with a frame that is where it was`() {
        let spot = PhotoSpot()
        spot.photo = frames.photo
        let ada = PhotoFace(face: .sample("ada"), guess: nil, isDrawn: true)
        let framer = Framer(face: ada, in: PhotoFaces(geometry: nil, takesFrames: true, faces: [ada.face]), spot: spot)
        #expect(!framer.isDone && framer.others.isEmpty && framer.frame == ada.face.frame)
        framer.grow(by: 20)
        #expect(framer.isDone)
    }
}

import CoreGraphics
import EleaEngine
import Testing

@testable import Elea

@MainActor
struct StageZoomTests {
    private let editor = FakeEditor()
    private let desk: EditDesk
    private let zoom: StageZoom

    /// The photo of 4000 by 3000 is 400 by 300 points in here, with 100 above and below it.
    init() throws {
        desk = EditDesk(editor, session: Session(device: "") { _ in throw Problem.Unreachable }, developer: try Developer(), side: 2)
        zoom = StageZoom(desk)
        zoom.size = CGSize(width: 400, height: 500)
    }

    private func pinch(at x: CGFloat, _ y: CGFloat, by distance: CGSize = .zero, x factor: Double) {
        zoom.follow(Pinch(centre: CGPoint(x: x, y: y), distance: distance, factor: factor))
    }

    private func isClose(_ place: CGRect?, _ x: Double, _ y: Double, _ width: Double, _ height: Double) -> Bool {
        guard let place else { return false }
        return zip([place.minX, place.minY, place.width, place.height], [x, y, width, height]).allSatisfy { abs($0 - $1) < 1e-6 }
    }

    @Test func `all of the photo shows until somebody enlarges it, and it does not get smaller`() {
        #expect(zoom.place == nil && zoom.scale == 1)
        pinch(at: 10, 10, by: CGSize(width: 50, height: 50), x: 0.5)
        #expect(zoom.place == nil)
    }

    @Test func `what is between the fingers stays there`() {
        pinch(at: 100, 250, x: 2)
        // A quarter across and half down it.
        #expect(isClose(zoom.place, -100, -50, 800, 600))
        pinch(at: 100, 250, by: CGSize(width: 30, height: -20), x: 1)
        #expect(isClose(zoom.place, -70, -70, 800, 600))
    }

    @Test func `its edges stay outside of the stage, and it in the middle where it is smaller`() {
        pinch(at: 200, 250, x: 1.5)
        #expect(isClose(zoom.place, -100, 25, 600, 450))
        pinch(at: 200, 250, by: CGSize(width: 900, height: 900), x: 1)
        #expect(isClose(zoom.place, 0, 25, 600, 450))
        pinch(at: 200, 250, x: 1000)
        #expect(zoom.scale == 32)
    }

    @Test func `a double tap goes to where a pixel of the photo is one of the screen, and back`() {
        zoom.toggle(at: CGPoint(x: 100, y: 250), density: 2)
        #expect(isClose(zoom.place, -400, -500, 2000, 1500), "4000 pixels of the photo in 4000 of the screen")
        zoom.toggle(at: CGPoint(x: 100, y: 250), density: 2)
        #expect(zoom.place == nil)
        editor.change { $0.crop.crop = CropBox(left: 0, top: 0, width: 800, height: 600) }
        desk.undo()
        zoom.toggle(at: CGPoint(x: 200, y: 250), density: 2)
        #expect(zoom.scale == 2.5, "a small one has not enough of them")
    }

    @Test func `another crop and another stage keep it within its edges`() {
        pinch(at: 0, 250, x: 2)
        editor.change { $0.crop.crop = CropBox(left: 0, top: 0, width: 1000, height: 3000) }
        desk.undo()
        zoom.size = CGSize(width: 600, height: 300)
        #expect(isClose(zoom.place, 200, -150, 200, 600))
    }

    @Test func `without a room nothing is enlarged`() {
        zoom.size = .zero
        pinch(at: 0, 0, x: 2)
        zoom.toggle(at: .zero, density: 2)
        #expect(zoom.place == nil)
    }

    @Test func `it goes without fingers as well`() {
        zoom.grow(isLarger: true)
        #expect(isClose(zoom.place, -100, 25, 600, 450))
        zoom.step(across: 1, down: 0)
        #expect(isClose(zoom.place, -200, 25, 600, 450), "up to its edge")
        zoom.step(across: -1, down: 0)
        #expect(isClose(zoom.place, 0, 25, 600, 450))
        zoom.grow(isLarger: false)
        #expect(!zoom.isEnlarged)
    }

    @Test func `grain is found by doublings, as long as there is memory for it`() {
        let size = PixelSize(width: 1200, height: 900)
        #expect([1, 1.4, 1.42, 2.8, 2.9].map(size.timesForGrain) == [1, 1, 2, 2, 2])
        #expect(PixelSize(width: 400, height: 300).timesForGrain(enlarged: 32) == 8)
    }
}

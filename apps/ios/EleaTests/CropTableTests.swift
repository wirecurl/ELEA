import CoreGraphics
import EleaEngine
import Foundation
import Testing

@testable import Elea

@MainActor
struct CropTableTests {
    private let editor = FakeEditor()
    private let session: Session
    private let desk: EditDesk
    private let table: CropTable
    /// Tenths of a pixel of the photo, which is 4000 by 3000.
    private let room = CGRect(x: 20, y: 30, width: 400, height: 500)

    init() throws {
        session = Session(device: "") { _ in throw Problem.Unreachable }
        desk = EditDesk(editor, session: session, developer: try Developer(), side: 2)
        table = CropTable(desk)
        table.room = room
    }

    @Test func `a crop fills the room as far as its shape allows`() {
        let lie = table.lie(in: room)
        #expect(lie == CropLie(scale: 0.1, middle: CGPoint(x: 220, y: 280)))
        #expect(lie.rect(of: desk.crop.crop) == CGRect(x: 20, y: 130, width: 400, height: 300))
        #expect(lie.origin(of: desk.crop.crop) == CGPoint(x: 20, y: 130))
    }

    @Test func `the photo stays while a side is dragged, and the crop goes back into the middle after that`() {
        let side = CropGrip(across: 1, down: 0)
        #expect(table.grip(at: CGPoint(x: 420, y: 280)) == side)
        table.begin()
        #expect(table.isTouched && !desk.isReshaping)
        table.grab()
        table.drag(side, by: CGSize(width: -200, height: 0))
        #expect(editor.now.reshapes == ["grab", "drag 1 0 by -2000 0"] && desk.isReshaping)
        let held = table.lie(in: room)
        #expect(held.scale == 0.1 && held.rect(of: desk.crop.crop) == CGRect(x: 20, y: 130, width: 200, height: 300))
        table.end()
        #expect(!table.isTouched && !desk.isReshaping && editor.now.drags == 1)
        #expect(table.lie(in: room) == CropLie(of: desk.crop.crop, in: room))
    }

    @Test func `a second finger takes back what the first one dragged`() {
        let before = desk.crop
        table.begin()
        table.grab()
        table.drag(CropGrip(across: 1, down: 0), by: CGSize(width: -200, height: 0))
        table.takeBack()
        #expect(desk.crop == before && editor.now.reshapes.last == "back")
        #expect(table.lie(in: room) == CropLie(of: before.crop, in: room))
    }

    @Test func `a second finger that comes later enlarges what the first one dragged`() {
        table.begin()
        table.grab()
        table.drag(CropGrip(across: 1, down: 0), by: CGSize(width: -200, height: 0))
        table.letGo()
        #expect(table.isTouched && editor.now.drags == 1, "a step of its own")
        #expect(desk.crop.crop.width == 2000 && table.lie(in: room) == CropLie(of: desk.crop.crop, in: room))
        table.pinch(at: CGPoint(x: 220, y: 280), by: .zero, factor: 2)
        #expect(desk.crop.crop.width == 1000)
        table.takeBack()
        #expect(desk.crop.crop.width == 1000, "there is nothing left to take back")
        table.end()
    }

    @Test func `fingers enlarge the photo where they are, and move it by what it is then`() {
        table.begin()
        table.pinch(at: CGPoint(x: 120, y: 230), by: CGSize(width: 10, height: -20), factor: 2)
        #expect(editor.now.reshapes == ["zoom 2.0 at 1000 1000", "drag 0 0 by -50 100"])
        table.pinch(at: .zero, by: CGSize(width: 2, height: 0), factor: 1)
        #expect(editor.now.reshapes.last == "drag 0 0 by -10 0" && editor.now.reshapes.count == 3)
    }

    @Test func `a finger feels a crop that comes to a usual ratio, once`() {
        editor.change { $0.crop.nearRatio = nil }
        desk.undo()
        table.begin()
        table.grab()
        table.drag(CropGrip(across: 0, down: 1), by: CGSize(width: 0, height: 10))
        #expect(table.ratios == 0)
        editor.change { $0.crop.nearRatio = .square }
        table.drag(CropGrip(across: 0, down: 1), by: CGSize(width: 0, height: 11))
        #expect(table.ratios == 1)
        table.drag(CropGrip(across: 0, down: 1), by: CGSize(width: 0, height: 12))
        #expect(table.ratios == 1)
    }

    @Test func `VoiceOver moves the crop, its size and its sides step by step`() {
        table.step(across: -1, down: 0)
        table.grow(isLarger: true)
        editor.change { $0.crop.crop = CropBox(left: 1000, top: 300, width: 2000, height: 1500) }
        desk.undo()
        #expect(desk.crop.part(of: CropGrip(across: -1, down: 0)) == 0.25 && desk.crop.part(of: CropGrip(across: 0, down: 1)) == 0.6)
        table.step(CropGrip(across: 0, down: 1), isForward: false)
        #expect(editor.now.reshapes == ["drag 0 0 by -400 0", "zoom 0.87 at 2000 1500", "drag 0 1 by -80 -60"])
        #expect(editor.now.drags == 3, "each is a step of its own")
    }

    @Test func `turning and mirroring go the way they say, each in one step`() {
        table.turn(isClockwise: true)
        #expect(table.turned == 90)
        table.turn(isClockwise: false)
        table.turn(isClockwise: false)
        table.mirror()
        #expect(table.turned == -90 && table.flips == 1)
        #expect(editor.now.reshapes == ["turn 1", "turn 3", "turn 3", "mirror"] && editor.now.drags == 4)
    }

    @Test func `straightening goes with a finger, and the picture follows once it is gone`() {
        let grip = desk.grip(of: .straighten)
        grip.onChange(2)
        #expect(desk.isReshaping && desk.grip(of: .straighten).value() == 2)
        grip.onLetGo()
        #expect(!desk.isReshaping)
        #expect(!desk.takes(.sixteenToNine) && desk.takes(.square))
    }

    @Test func `levelling says when it changes nothing`() {
        desk.level()
        #expect(session.notices.current == nil && editor.now.drags == 1)
        editor.change { $0.levelling = .level }
        desk.level()
        #expect(session.notices.current?.text == String(localized: .editAutomaticLevel))
        editor.change { $0.levelling = .unclear }
        desk.level()
        #expect(session.notices.current?.text == String(localized: .editAutomaticUnclear))
    }

    @Test func `nothing of it changes while the edit is saved`() async throws {
        let gate = DispatchSemaphore(value: 0)
        let editor = FakeEditor(gate: gate)
        let desk = EditDesk(editor, session: Session(device: "") { _ in throw Problem.Unreachable }, developer: try Developer(), side: 2)
        let saving = Task { await desk.save() }
        for _ in 0..<500 where !desk.isSaving { try await Task.sleep(for: .milliseconds(10)) }
        CropTable(desk).step(across: 1, down: 0)
        #expect(editor.now.reshapes.isEmpty)
        gate.signal()
        _ = await saving.value
    }
}

import CoreGraphics
import EleaEngine
import Foundation
import Testing

@testable import Elea

@MainActor
struct PhotoEditingTests {
    private func session(_ answers: FakeEngine.Answers) async -> (session: Session, engine: FakeEngine) {
        let engine = FakeEngine(answers)
        let session = Session(device: "") { engine.opened(for: $0) }
        await session.start()
        return (session, engine)
    }

    private func desk(_ editor: FakeEditor) async throws -> (desk: EditDesk, session: Session, engine: FakeEngine) {
        let (session, engine) = await session(.init(account: FakeEngine.anna, openings: [1: .ready(editor: editor)]))
        let editing = PhotoEditing(.sample(1), session: session, side: 2)
        await editing.open()
        guard case .ready(let desk) = editing.state else { throw Problem.Failed(details: "\(editing.state)") }
        return (desk, session, engine)
    }

    @Test func `says why a photo does not open, and opens it once it can`() async throws {
        let (session, engine) = await session(.init(account: FakeEngine.anna, openings: [1: .locked(lock: .lookAway)]))
        let editing = PhotoEditing(.sample(1), session: session, side: 2)
        await editing.open()
        guard case .locked(.lookAway) = editing.state else { throw Problem.Failed(details: "\(editing.state)") }
        engine.change { $0.openings = [:] }
        await editing.open()
        guard case .failed(.Unreachable) = editing.state else { throw Problem.Failed(details: "\(editing.state)") }
        engine.change { $0.openings = [1: .ready(editor: FakeEditor())] }
        await editing.open()
        guard case .ready(let desk) = editing.state else { throw Problem.Failed(details: "\(editing.state)") }
        await editing.open()
        guard case .ready(let same) = editing.state else { throw Problem.Failed(details: "\(editing.state)") }
        #expect(same === desk, "what was changed is not lost")
    }

    @Test func `waits for the light of the sensor while the server makes it, but not for ever`() async throws {
        let openings: [Int64: Opening] = [1: .ready(editor: FakeEditor())]
        let (session, engine) = await session(.init(account: FakeEngine.anna, openings: openings, makings: 1000))
        let editing = PhotoEditing(.sample(1), session: session, side: 2, pause: .zero)
        await editing.open()
        guard case .locked(.lightAway) = editing.state else { throw Problem.Failed(details: "\(editing.state)") }
        #expect(EditLock.lightAway.mayPass && EditLock.mapAway.mayPass && !EditLock.mapGone.mayPass && !EditLock.notYet.mayPass)
        engine.change { $0.makings = 3 }
        await editing.open()
        guard case .ready = editing.state else { throw Problem.Failed(details: "\(editing.state)") }
        #expect(engine.now.makings == 0)
    }

    @Test func `starts from the light of the sensor once no finger holds anything`() async throws {
        let editor = FakeEditor()
        let (desk, _, _) = try await desk(editor)
        editor.change { $0.searches = [.making, .unknown, .found(light: FakeLight())] }
        desk.isTouched = true
        await desk.followLight(long: 0)
        #expect(editor.now.searches.isEmpty && editor.now.lights.isEmpty)
        desk.grip(of: .temperature).onChange(20)
        desk.grip(of: .temperature).onLetGo()
        #expect(editor.now.lights.isEmpty, "the finger may be on the next")
        desk.isTouched = false
        try await settled { editor.now.lights == ["start"] }

        editor.change { $0.searches = [.refused] }
        desk.reshape { $0.mirror() }
        await desk.followLight(long: 0)
        #expect(editor.now.lights == ["start"])
        desk.letGo()
        #expect(editor.now.lights == ["start", "leave"])
        desk.letGo()
        #expect(editor.now.lights.count == 2, "once")
    }

    @Test func `light that comes while an edit is saved waits, and says nothing of what went wrong`() async throws {
        let gate = DispatchSemaphore(value: 0)
        let editor = FakeEditor(gate: gate)
        let (desk, _, _) = try await desk(editor)
        editor.change {
            $0.problem = .InTrash
            $0.searches = [.found(light: FakeLight())]
        }
        let saving = Task { await desk.save() }
        try await settled { desk.isSaving }
        await desk.followLight(long: 0)
        #expect(editor.now.lights.isEmpty)
        gate.signal()
        #expect(await !saving.value)
        #expect(editor.now.lights == ["start"] && desk.problem == .InTrash)
    }

    @Test func `a server that cannot say is asked a few times`() async throws {
        let editor = FakeEditor()
        let (desk, _, _) = try await desk(editor)
        editor.change { $0.searches = Array(repeating: .unknown, count: 9) }
        await desk.followLight(long: 0)
        #expect(editor.now.searches.count == 5)
        editor.change { $0.searches = Array(repeating: .making, count: 50) }
        await desk.followLight(long: 0)
        #expect(editor.now.searches.count == 29 && editor.now.lights.isEmpty)
    }

    private func settled(_ isTrue: () -> Bool) async throws {
        for _ in 0..<500 where !isTrue() { try await Task.sleep(for: .milliseconds(10)) }
        #expect(isTrue())
    }

    @Test func `saves an edit, which can be taken back`() async throws {
        let editor = FakeEditor()
        let (desk, session, engine) = try await desk(editor)
        editor.change { $0.problem = .InTrash }
        #expect(await !desk.save())
        #expect(desk.problem == .InTrash && !desk.isSaving && session.notices.current == nil)
        editor.change { $0.problem = nil }
        desk.undo()
        #expect(desk.problem == nil, "it goes with the next change")
        #expect(await desk.save())
        #expect(editor.now.saves == 1 && session.notices.current?.text == String(localized: .editSaved))
        await session.notices.undo()
        #expect(engine.now.undone == ["the edit"])
    }

    @Test func `nothing changes while it is saved, also not by a finger that is on the photo`() async throws {
        let gate = DispatchSemaphore(value: 0)
        let editor = FakeEditor(gate: gate)
        editor.change {
            $0.laid = LaidLook(offer: "golden", name: nil, strength: 80, isMixable: true, isExact: false)
            $0.problem = .InTrash
        }
        let (desk, _, _) = try await desk(editor)
        var ticks = 0
        let swipe = DialStroke(desk.grip(of: .contrast), across: 400) { _ in ticks += 1 }
        swipe.begin(at: .zero)
        swipe.move(to: CGPoint(x: 20, y: 0), isSure: true)
        #expect(desk.grip(of: .contrast).value() == 10 && ticks == 1)

        let saving = Task { await desk.save() }
        for _ in 0..<500 where !desk.isSaving { try await Task.sleep(for: .milliseconds(10)) }
        swipe.move(to: CGPoint(x: 120, y: 0), isSure: true)
        swipe.cancel()
        desk.strength.onChange(20)
        desk.looks.lay(nil)
        desk.looks.setFitted(false)
        desk.undo()
        #expect(editor.now.amounts == [.contrast: 10] && editor.now.ground == 1 && ticks == 1)
        #expect(editor.now.laid?.strength == 80 && editor.now.laid?.isExact == false)

        gate.signal()
        #expect(await !saving.value)
        swipe.move(to: CGPoint(x: 140, y: 0), isSure: true)
        #expect(desk.grip(of: .contrast).value() > 10, "it goes on when that failed")
    }

    @Test func `saves only once the chosen look is on the photo`() async throws {
        let gate = DispatchSemaphore(value: 0)
        let editor = FakeEditor(gate: gate)
        editor.change { $0.state.isWorthSaving = true }
        let (desk, _, _) = try await desk(editor)
        #expect(desk.canSave)
        desk.looks.lay(LookOffer(id: "golden", kind: .builtIn(key: "golden")))
        #expect(!desk.canSave)
        gate.signal()
        for _ in 0..<500 where !desk.canSave { try await Task.sleep(for: .milliseconds(10)) }
        #expect(desk.canSave && editor.now.laid?.offer == "golden")
    }

    @Test func `compares only what has light and colour`() async throws {
        let editor = FakeEditor()
        editor.change { $0.state.hasColour = true }
        let (desk, _, _) = try await desk(editor)
        desk.preview.isPlain = true
        desk.redo()
        #expect(desk.preview.isPlain)
        editor.change { $0.state.hasColour = false }
        desk.reset()
        #expect(!desk.preview.isPlain)
    }

    @Test func `what the server does not draw is not offered`() async throws {
        let all = try await desk(FakeEditor()).desk
        #expect(all.amounts(of: .detail) == EditPart.detail.amounts && all.draws(.vertical))
        let editor = FakeEditor()
        editor.change { $0.undrawn = [.sharpness, .noise, .colourNoise, .grain, .vertical] }
        let some = try await desk(editor).desk
        #expect(some.amounts(of: .detail) == [.texture, .clarity, .dehaze, .vignette] && !some.draws(.vertical))
    }

    @Test func `a drag along a slider is one step, which the looks follow once it ends`() async throws {
        let editor = FakeEditor()
        editor.change { $0.amounts = [.contrast: 12] }
        let (desk, _, engine) = try await desk(editor)
        engine.change { $0.looks = LookOffers(offers: [LookOffer(id: "golden", kind: .builtIn(key: "golden"))], later: 0) }
        #expect(desk.grip(of: .contrast).value() == 12 && desk.grip(of: .exposure).dial.isNeutral)
        await desk.looks.read()
        desk.looks.want("golden")
        for _ in 0..<500 where desk.looks["golden"] == nil { try await Task.sleep(for: .milliseconds(10)) }

        for value in [0.5, 0.55, 0.6] { desk.grip(of: .exposure).onChange(value) }
        #expect(desk.grip(of: .exposure).value() == 0.6 && editor.now.drags == 0)
        try await Task.sleep(for: .milliseconds(50))
        #expect(editor.now.fitted == ["golden"], "a finger does not wait for them")
        desk.grip(of: .exposure).onLetGo()
        #expect(editor.now.drags == 1)
        for _ in 0..<500 where editor.now.fitted.count < 2 { try await Task.sleep(for: .milliseconds(10)) }
        #expect(editor.now.fitted == ["golden", "golden"])

        desk.grip(of: .contrast).reset()
        #expect(desk.grip(of: .contrast).dial.isNeutral && desk.grip(of: .exposure).value() == 0.6 && editor.now.drags == 2)
        editor.change { $0.amounts[.exposure] = -1 }
        desk.undo()
        #expect(desk.grip(of: .exposure).value() == -1, "it shows what was there before")

        let takeBack = desk.grip(of: .exposure).remember()
        desk.grip(of: .exposure).onChange(3)
        takeBack()
        #expect(desk.grip(of: .exposure).value() == -1 && editor.now.amounts[.exposure] == -1)
    }

    @Test func `keeps light and colour as a preset`() async throws {
        let editor = FakeEditor()
        let (desk, session, _) = try await desk(editor)
        try await desk.createPreset("Evening", in: "Film", isWhole: false)
        #expect(editor.now.presets == ["Evening, Film, without exposure"])
        #expect(session.notices.current?.text == String(localized: .presetSaved("Evening")))
        editor.change { $0.problem = .TooManyPresets }
        await #expect(throws: Problem.TooManyPresets) { try await desk.createPreset("Night", in: nil, isWhole: true) }
    }

    @Test func `lets go of the photo once it is closed`() async throws {
        weak var preview: EditPreview?
        weak var looks: Looks?
        weak var left: FakeEditor?
        try await {
            let editor = FakeEditor()
            let (desk, _, engine) = try await desk(editor)
            (preview, looks, left) = (desk.preview, desk.looks, editor)
            desk.preview.stage = PixelSize(width: 40, height: 30)
            desk.looks.want("golden")
            try await Task.sleep(for: .milliseconds(200))
            desk.close()
            engine.change { $0.openings = [:] }
        }()
        for _ in 0..<200 where preview != nil || looks != nil || left != nil { try await Task.sleep(for: .milliseconds(10)) }
        #expect(preview == nil && looks == nil && left == nil)
    }

    @Test func `goes back to the original, which can be taken back as well`() async throws {
        let (session, engine) = await session(.init(account: FakeEngine.anna, photos: [.sample(1)], edits: [1: .ready]))
        let model = try #require(ViewerModel(key: 1, of: session.library, session: session))
        await model.readEdit()
        #expect(model.isEdited && model.canEdit)
        try await session.resetEdits(of: [1])
        await model.readEdit()
        #expect(!model.isEdited && session.notices.current?.text == String(localized: .editResetDone))
        await session.notices.undo()
        #expect(engine.now.undone.count == 1)
    }
}

import EleaEngine
import Foundation
import Testing

@testable import Elea

@MainActor
struct LooksTests {
    private static let builtIn = ["clear", "golden", "soft"].map { LookOffer(id: $0, kind: .builtIn(key: $0)) }
    private static let offers = [LookOffer(id: "auto", kind: .correction)] + builtIn

    private func looks(
        for editor: FakeEditor,
        _ offers: [LookOffer] = offers,
        later: UInt32 = 0
    ) async -> (looks: Looks, session: Session, engine: FakeEngine) {
        let engine = FakeEngine(.init(account: FakeEngine.anna, looks: LookOffers(offers: offers, later: later)))
        let session = Session(device: "") { engine.opened(for: $0) }
        await session.start()
        let looks = Looks(for: editor, session: session, side: 2)
        await looks.read()
        return (looks, session, engine)
    }

    private func wait(until isTrue: () -> Bool) async throws {
        for _ in 0..<500 where !isTrue() { try await Task.sleep(for: .milliseconds(10)) }
        #expect(isTrue())
    }

    @Test func `fits the looks on the screen, and anew once the photo is another`() async throws {
        let editor = FakeEditor()
        let (looks, _, _) = await looks(for: editor)
        #expect(looks.offers == Self.offers && looks.chosen == nil)
        looks.want("golden")
        looks.want("soft")
        try await wait { looks["soft"]?.tile != nil && looks.plain != nil }
        #expect(editor.now.fitted == ["golden", "soft"])

        looks.unwant("golden")
        looks.followEdit()
        try await Task.sleep(for: .milliseconds(50))
        #expect(editor.now.fitted.count == 2, "the photo is the same")

        editor.undo()
        looks.followEdit()
        #expect(looks["soft"]?.tile != nil, "the picture of before stays until there is another")
        try await wait { editor.now.fitted == ["golden", "soft", "soft"] }
    }

    @Test func `lays on the one that was chosen last`() async throws {
        let editor = FakeEditor(gate: DispatchSemaphore(value: 0))
        let (looks, _, _) = await looks(for: editor)
        var changes = 0
        looks.onChange = { changes += 1 }
        looks.want("soft")
        looks.lay(Self.builtIn[0])
        looks.lay(Self.builtIn[1])
        #expect(looks.awaited == "golden" && looks.laid == nil && changes == 0)
        for _ in 0..<3 { editor.gate?.signal() }
        try await wait { looks.laid != nil }
        #expect(looks.awaited == nil && looks.chosen == Self.builtIn[1] && looks.laid?.strength == 100 && changes == 1)
        #expect(editor.now.laid?.offer == "golden")
        looks.lay(nil)
        #expect(looks.laid == nil && changes == 2)
    }

    @Test func `fits a look again when something was undone meanwhile`() async throws {
        let editor = FakeEditor(gate: DispatchSemaphore(value: 0))
        let (looks, _, _) = await looks(for: editor)
        looks.want("golden")
        editor.gate?.signal()
        try await wait { looks["golden"]?.look != nil }
        // Before the page was told of it.
        editor.undo()
        looks.lay(Self.builtIn[1])
        #expect(looks.laid == nil)
        editor.gate?.signal()
        try await wait { looks.chosen == Self.builtIn[1] }
        #expect(editor.now.fitted == ["golden", "golden"])
    }

    @Test func `says when a look cannot be had, and tries again when asked`() async throws {
        let editor = FakeEditor()
        editor.change {
            $0.fitProblem = .offline
            $0.away = ["golden"]
        }
        let (looks, session, _) = await looks(for: editor)
        looks.want("golden")
        try await wait { looks["golden"] != nil }
        looks.lay(Self.builtIn[1])
        try await wait { looks.awaited == nil }
        #expect(looks.laid == nil && session.notices.current?.text == String(localized: .lookAway))

        editor.change { $0.away = [] }
        looks.lay(Self.builtIn[1])
        try await wait { looks.laid != nil }
        #expect(looks.laid?.isExact == true && session.notices.current?.text == String(localized: .lookUnfitted))

        editor.change { $0.fitProblem = nil }
        looks.setFitted(true)
        try await wait { looks.laid?.isExact == false }
        looks.setFitted(false)
        #expect(looks.laid?.isExact == true)
    }

    @Test func `changes the strength of a look that has one`() async throws {
        let editor = FakeEditor()
        let (looks, _, _) = await looks(for: editor)
        looks.setStrength(30)
        #expect(editor.now.strengths.isEmpty, "there is no look")
        looks.lay(Self.builtIn[1])
        try await wait { looks.laid != nil }
        for strength in [80.0, 70, 70, 60] { looks.setStrength(strength) }
        looks.letGo()
        #expect(editor.now.strengths == [80, 70, 60] && editor.now.drags == 1 && looks.laid?.strength == 60)
        editor.change { $0.laid?.isMixable = false }
        looks.followEdit()
        looks.setStrength(50)
        #expect(editor.now.strengths.last == 60)
    }

    @Test func `reads presets again once they are others`() async throws {
        let editor = FakeEditor()
        let (looks, session, engine) = await looks(for: editor)
        looks.want("golden")
        try await wait { looks["golden"] != nil }
        await looks.read()
        engine.change { $0.looks = LookOffers(offers: Self.offers + [.preset("p", "Evening")], later: 2) }
        engine.tell(.presetsChanged)
        try await wait { session.presetChanges == 1 }
        await looks.read()
        #expect(looks.offers.last?.title == "Evening" && looks.later == 2)
        try await wait { editor.now.fitted == ["golden", "golden"] }
    }

    @Test func `puts presets on shelves by their group and name`() {
        let offers =
            Self.offers + [
                .preset("1", "B"), .preset("2", "b 10", in: "Film"), .preset("3", "B 9", in: "Film"), .preset("4", "x", in: "Beach"),
                .preset("5", "a"),
            ]
        let shelves = LookShelf.shelves(of: offers)
        #expect(shelves.map(\.id) == [.builtIn, .group("Beach"), .group("Film"), .ungrouped])
        #expect(shelves.map { $0.offers.map(\.id) } == [["clear", "golden", "soft"], ["4"], ["3", "2"], ["5", "1"]])
        #expect(LookShelf.shelves(of: []).map(\.id) == [.builtIn], "while they are read")
    }

    @Test func `tells what a preset leaves out`() {
        let notes = [
            PresetNote(kind: .profile, detail: "Camera"), PresetNote(kind: .parametricCurve, detail: nil),
            PresetNote(kind: .other, detail: "Haze"),
        ]
        let remarks = LookOffer.preset("1", "Film", notes: notes).remarks
        #expect(remarks.count == 2 && remarks[0].contains("Camera") && remarks[0].contains("Haze"))
        #expect(remarks[1].contains(String(localized: .presetNoteParametricCurve)))
        #expect(LookOffer.preset("1", "Film").remarks.isEmpty && Self.offers.flatMap(\.remarks).isEmpty)
        #expect(LookOffer(id: "look:new", kind: .builtIn(key: "new")).title == "new", "one of a later version")
    }
}

private extension LookOffer {
    static func preset(_ id: String, _ name: String, in group: String? = nil, notes: [PresetNote] = []) -> LookOffer {
        LookOffer(id: id, kind: .preset(name: name, group: group, notes: notes))
    }
}

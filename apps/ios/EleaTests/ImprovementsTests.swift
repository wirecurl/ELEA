import CoreGraphics
import EleaEngine
import Foundation
import Testing

@testable import Elea

@MainActor
struct ImprovementsTests {
    private let editor = FakeEditor(gate: DispatchSemaphore(value: 0))
    private let desk: EditDesk
    private let improvements: Improvements

    init() throws {
        desk = EditDesk(editor, session: Session(device: "") { _ in throw Problem.Unreachable }, developer: try Developer(), side: 2)
        improvements = Improvements(desk, rest: .zero)
        editor.change {
            $0.starts["sky"] = [
                ImprovementStart(improvement: .bluer, suit: .suits(strength: 55)),
                ImprovementStart(improvement: .dramatic, suit: .not(reason: .noClouds)),
                ImprovementStart(improvement: .evening, suit: .suits(strength: 40)),
            ]
        }
    }

    private func answer() { editor.gate?.signal() }

    private func until(_ isSo: () -> Bool) async throws {
        for _ in 0..<300 where !isSo() { try await Task.sleep(for: .milliseconds(10)) }
        try #require(isSo())
    }

    /// As the page does.
    private func change(_ act: () -> Void) {
        act()
        improvements.follow()
    }

    private func find() async throws {
        improvements.follow()
        answer()
        try await until { improvements.state(of: .sky) != .searching }
    }

    private func tile(_ improvement: Improvement?) throws -> Improvements.Tile {
        try #require(improvements.tiles.first { $0.improvement == improvement })
    }

    @Test func `the sky is looked for by itself, and then there is what suits it`() async throws {
        improvements.follow()
        improvements.follow()
        #expect(improvements.parts == [.photo, .sky] && improvements.part == .photo && improvements.tiles.isEmpty)
        improvements.open(.sky)
        #expect(improvements.state == .searching && improvements.told == String(localized: .editSkySearching))
        #expect(
            improvements.tiles.map(\.improvement) == [nil, .bluer, .dramatic, .evening] && improvements.tiles.allSatisfy { $0.stage == nil }
        )

        answer()
        try await until { improvements.state == .found }
        #expect(editor.now.sought == [.sky], "once")
        #expect(improvements.tiles.map(\.improvement) == [nil, .bluer, .evening] && improvements.tiles.allSatisfy { $0.stage != nil })
        #expect(improvements.told == String(localized: .editImproveNoClouds))
        #expect(improvements.laid == nil && !desk.state.canUndo)
    }

    @Test func `where the server finds no skies there is only the whole photo`() {
        editor.change { $0.offer = .none }
        improvements.follow()
        improvements.open(.sky)
        #expect(improvements.parts.isEmpty && improvements.part == .photo && editor.now.sought.isEmpty)
    }

    @Test func `one takes the place of the other, and a second tap takes it away`() async throws {
        try await find()
        improvements.open(.sky)
        change { improvements.choose(try! tile(.bluer)) }
        #expect(improvements.laid?.improvement == .bluer && improvements.laid?.strength == 55)
        change { improvements.choose(try! tile(.evening)) }
        #expect(improvements.laid?.improvement == .evening && improvements.laid?.strength == 40)
        change { improvements.choose(try! tile(.evening)) }
        #expect(improvements.laid == nil)
        change { improvements.choose(try! tile(nil)) }
        #expect(editor.now.improved == ["bluer 55", "evening 40", "none"], "there was nothing to take away any more")
    }

    @Test func `its strength is turned in one step and never to where it is none`() async throws {
        try await find()
        improvements.open(.sky)
        #expect(improvements.strength.dial.value == 0)
        change { improvements.choose(try! tile(.bluer)) }
        #expect(improvements.strength.dial.neutral == 55 && improvements.strength.dial.range == 1...100)
        let drags = editor.now.drags
        for strength in [30.0, 0] { change { improvements.strength.onChange(strength) } }
        #expect(editor.now.drags == drags && improvements.laid?.strength == 1)
        change(improvements.strength.onLetGo)
        #expect(editor.now.drags == drags + 1 && improvements.tiles.count == 3)
    }

    @Test func `a finger on the photo turns it all the way before the page hears of it`() async throws {
        try await find()
        improvements.open(.sky)
        change { improvements.choose(try! tile(.bluer)) }
        let stroke = DialStroke(improvements.strength, across: 400, onTick: { _ in })
        stroke.begin(at: CGPoint(x: 300, y: 100))
        for x in [280, 240, 200] { stroke.move(to: CGPoint(x: x, y: 100), isSure: true) }
        stroke.end()
        #expect(improvements.laid?.strength == 30)
    }

    @Test func `only what is another is drawn again`() async throws {
        try await find()
        improvements.open(.sky)
        await improvements.draw()
        #expect(editor.now.tiles == ["none 0", "bluer 55", "evening 40"])
        #expect(improvements.tiles.allSatisfy { improvements.picture(of: $0) != nil })
        change { improvements.choose(try! tile(.bluer)) }
        await improvements.draw()
        #expect(editor.now.tiles.count == 3, "each is as it was")
        change { improvements.strength.onChange(70) }
        await improvements.draw()
        #expect(editor.now.tiles.dropFirst(3) == ["bluer 70"])

        improvements.open(.photo)
        await improvements.draw()
        improvements.open(.sky)
        await improvements.draw()
        #expect(editor.now.tiles.count == 4)
        change { editor.change { $0.ground += 1 } }
        await improvements.draw()
        #expect(editor.now.tiles.count == 7, "the photo below is another")
    }

    @Test func `what is not there is said and not looked for again`() async throws {
        editor.change { $0.findings = [.nothingClear] }
        try await find()
        improvements.open(.sky)
        #expect(improvements.state == .none && improvements.tiles.isEmpty && improvements.told == String(localized: .editSkyNone))
        #expect(editor.now.sought == [.sky])
    }

    @Test func `next to nothing of a sky is none`() async throws {
        editor.change { $0.starts = [:] }
        try await find()
        improvements.open(.sky)
        #expect(improvements.state == .none && improvements.tiles.isEmpty)
    }

    @Test func `a failure is said to who chooses the sky, which tries again`() async throws {
        editor.change { $0.findings = [.failed(problem: .busy), .failed(problem: .noMemory)] }
        try await find()
        improvements.follow()
        #expect(improvements.state(of: .sky) == .failed(.busy) && editor.now.sought == [.sky], "not by itself")
        improvements.open(.sky)
        #expect(improvements.state == .searching)
        answer()
        try await until { improvements.state == .failed(.noMemory) }
        improvements.retry()
        answer()
        try await until { improvements.state == .found }
        #expect(editor.now.sought.count == 3)
    }

    @Test func `it goes on only while somebody sees the app`() async throws {
        improvements.follow()
        improvements.disappear()
        improvements.follow()
        answer()
        try await until { !editor.now.sought.isEmpty }
        try await Task.sleep(for: .milliseconds(50))
        #expect(editor.now.sought == [.sky] && improvements.state(of: .sky) == .searching, "nobody asked again")
        editor.change { $0.known = [] }
        improvements.appear()
        answer()
        try await until { improvements.state(of: .sky) == .found }
        #expect(editor.now.sought.count == 2)
    }

    @Test func `what the masks found already is not looked for`() async throws {
        editor.change { $0.known = [.sky] }
        improvements.open(.sky)
        try await until { improvements.state == .found }
        #expect(editor.now.sought.isEmpty)
    }

    @Test func `it says what there is no room for`() async throws {
        editor.change { $0.skyIsFull = true }
        improvements.open(.sky)
        #expect(improvements.state == .full && improvements.told == String(localized: .editSubjectsMost) && editor.now.sought.isEmpty)
        editor.change {
            ($0.skyIsFull, $0.known, $0.improvingLimit) = (false, [.sky], .masks(most: 8))
        }
        improvements.follow()
        try await until { improvements.state == .found }
        #expect(improvements.tiles.map { $0.stage == nil } == [false, true, true])
        let told = [LocalizedStringResource.editMasksMost(8), .editImproveNoClouds].map { String(localized: $0) }
        #expect(improvements.told == told.joined(separator: " "))
        improvements.choose(try tile(.bluer))
        #expect(editor.now.improved.isEmpty)
    }
}

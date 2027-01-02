import EleaEngine
import Foundation
import Testing

@testable import Elea

@MainActor
struct MaskSearchTests {
    private let editor = FakeEditor(gate: DispatchSemaphore(value: 0))
    private let desk: EditDesk
    private let masking: Masking
    private let search: MaskSearch

    init() throws {
        desk = EditDesk(editor, session: Session(device: "") { _ in throw Problem.Unreachable }, developer: try Developer(), side: 2)
        masking = Masking(desk)
        search = MaskSearch(desk, for: masking)
    }

    private func answer() { editor.gate?.signal() }

    /// Waits until something is so that comes of an answer.
    private func until(_ isSo: () -> Bool) async throws {
        for _ in 0..<300 where !isSo() { try await Task.sleep(for: .milliseconds(10)) }
        try #require(isSo())
    }

    @Test func `what the server finds becomes a mask that is chosen, and is looked for once`() async throws {
        search.add(.subject, .subject)
        #expect(search.wanted?.new == .subject && masking.all.isEmpty && !search.isAwaited, "saving does not wait for it")
        answer()
        try await until { search.wanted == nil }
        #expect(masking.mask?.kind == .subject && masking.showsArea && search.notice == nil)
        search.add(.background, .subject)
        #expect(search.wanted == nil && masking.index == 1 && masking.mask?.kind == .background && editor.now.sought == [.subject])
    }

    @Test func `while a finger is on the editor nothing is added`() async throws {
        desk.isTouched = true
        search.add(.sky, .sky)
        answer()
        try await until { !editor.now.sought.isEmpty }
        try await Task.sleep(for: .milliseconds(50))
        #expect(search.wanted != nil && masking.all.isEmpty)
        desk.isTouched = false
        try await until { search.wanted == nil }
        #expect(masking.mask?.kind == .sky)
    }

    @Test func `what is given up does not come any more`() async throws {
        search.add(.subject, .subject)
        #expect(search.drop() && search.wanted == nil && !search.drop())
        answer()
        try await until { !editor.now.sought.isEmpty }
        try await Task.sleep(for: .milliseconds(50))
        #expect(masking.all.isEmpty && search.notice == nil)
    }

    @Test func `a shape is part of the edit that saving waits for`() async throws {
        masking.add(.circle)
        search.add(.sky, .sky, joining: .subtract)
        #expect(search.isAwaited)
        async let isWhole = search.settle()
        answer()
        #expect(await isWhole)
        #expect(masking.shapes.map(\.kind) == [.circle, .sky] && masking.alone?.joining == .subtract)
    }

    @Test func `saving stops where a shape is not found`() async throws {
        editor.change { $0.findings = [.nothingClear] }
        masking.add(.circle)
        search.add(.sky, .sky, joining: .add)
        let wanted = try #require(search.wanted)
        async let isWhole = search.settle()
        answer()
        #expect(await !isWhole)
        #expect(search.notice == .none(wanted) && masking.shapes.count == 1)
        search.hush()
        #expect(search.notice == nil)
    }

    @Test func `a shape for a mask that is no longer chosen is dropped`() async throws {
        masking.add(.circle)
        masking.add(.gradient)
        search.add(.sky, .sky, joining: .add)
        search.follow()
        #expect(search.wanted != nil, "it is still the one")
        masking.choose(0)
        search.follow()
        #expect(search.wanted == nil)
        answer()
        try await until { !editor.now.sought.isEmpty }
        #expect(masking.all.map(\.shapes.count) == [1, 1])
    }

    @Test func `what failed can be tried again where that may help`() async throws {
        editor.change { $0.findings = [.failed(problem: .busy), .failed(problem: .turnedOff)] }
        search.add(.subject, .subject)
        answer()
        try await until { search.notice != nil }
        #expect(search.notice?.canPass == true)
        search.retry()
        #expect(search.notice == nil && search.wanted?.new == .subject)
        answer()
        try await until { search.notice != nil }
        #expect(search.notice?.canPass == false)
    }

    @Test func `a connection that broke while nobody saw the app is made again once somebody does`() async throws {
        editor.change { $0.findings = [.failed(problem: .offline), .found, .failed(problem: .offline)] }
        search.add(.subject, .subject)
        search.disappear()
        answer()
        try await until { editor.now.sought.count == 1 }
        try await Task.sleep(for: .milliseconds(50))
        #expect(search.wanted != nil && search.notice == nil)
        answer()
        search.appear()
        try await until { search.wanted == nil }
        #expect(masking.mask?.kind == .subject)

        search.add(.sky, .sky)
        answer()
        try await until { search.notice != nil }
        #expect(editor.now.sought.count == 3, "somebody saw it break")
    }

    @Test func `what the photo takes no more of is said`() async throws {
        search.add(.subject, .subject)
        editor.change { $0.searchLimit = .subjects(most: 2) }
        answer()
        try await until { search.wanted == nil }
        #expect(search.notice == .full(.subjects(most: 2)) && masking.all.isEmpty)
    }
}

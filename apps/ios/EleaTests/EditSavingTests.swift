import EleaEngine
import Foundation
import Testing

@testable import Elea

@MainActor
struct EditSavingTests {
    private let editor = FakeEditor(gate: DispatchSemaphore(value: 0))
    private let desk: EditDesk
    private let masking: Masking
    private let search: MaskSearch
    private let saving: EditSaving

    /// A circle that the sky is to be taken from.
    init() throws {
        desk = EditDesk(editor, session: Session(device: "") { _ in throw Problem.Unreachable }, developer: try Developer(), side: 2)
        masking = Masking(desk)
        search = MaskSearch(desk, for: masking)
        saving = EditSaving(desk, once: search)
        editor.change { $0.state.isWorthSaving = true }
        masking.add(.circle)
        search.add(.sky, .sky, joining: .subtract)
    }

    /// Answers the search, and lets go of what is saved then.
    private func answer() { for _ in 0..<2 { editor.gate?.signal() } }

    /// Saves, and says whether that came to its end after something else was done meanwhile.
    private func saves(while act: () -> Void) async throws -> Bool {
        var isDone = false
        saving.save { isDone = true }
        try await Task.sleep(for: .milliseconds(50))
        #expect(saving.isWaiting && !isDone && editor.now.saves == 0)
        act()
        for _ in 0..<300 where saving.isWaiting || desk.isSaving || editor.now.sought.isEmpty {
            try await Task.sleep(for: .milliseconds(10))
        }
        try await Task.sleep(for: .milliseconds(100))
        #expect(!saving.isWaiting && !desk.isSaving && editor.now.saves == (isDone ? 1 : 0))
        return isDone
    }

    @Test func `saves once the edit has all that is to be part of it`() async throws {
        #expect(try await saves(while: answer))
        #expect(masking.shapes.map(\.kind) == [.circle, .sky])
    }

    @Test func `what is discarded while it waits is not saved`() async throws {
        let isSaved = try await saves {
            // As the page does when it goes.
            saving.giveUp()
            search.drop()
            answer()
        }
        #expect(!isSaved)
    }

    @Test func `who gives up only the waiting goes on with the edit and can save it later`() async throws {
        let isSaved = try await saves {
            saving.giveUp()
            answer()
        }
        #expect(!isSaved && search.notice == nil && masking.shapes.count == 2)
        #expect(saving.isPossible)
        saving.save {}
        for _ in 0..<300 where editor.now.saves == 0 { try await Task.sleep(for: .milliseconds(10)) }
        #expect(editor.now.saves == 1)
    }

    @Test func `who gives up only the search saves the rest`() async throws {
        let isSaved = try await saves {
            search.drop()
            answer()
        }
        #expect(isSaved && masking.shapes.count == 1)
    }

    @Test func `nothing is saved where that was not found`() async throws {
        editor.change { $0.findings = [.nothingClear] }
        #expect(try await !saves(while: answer))
        #expect(search.notice != nil && saving.isPossible)
    }
}

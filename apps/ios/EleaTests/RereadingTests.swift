import Foundation
import Testing

@testable import Elea

@MainActor
struct RereadingTests {
    /// Something to read, each time only once that is allowed.
    @MainActor
    private final class Source {
        var value = 0
        private(set) var begun = 0
        private(set) var read: [Int] = []
        private var gates: [CheckedContinuation<Void, Never>] = []

        func look() async {
            begun += 1
            let seen = value
            await withCheckedContinuation { gates.append($0) }
            read.append(seen)
        }

        func allow() { gates.removeFirst().resume() }
    }

    private func wait(until isTrue: () -> Bool) async throws {
        for _ in 0..<500 where !isTrue() { try await Task.sleep(for: .milliseconds(10)) }
        #expect(isTrue())
    }

    @Test func `whoever asks while it reads gets what is there by then, in one go for all`() async throws {
        let source = Source()
        let rereading = Rereading { await source.look() }
        let first = Task { await rereading.again() }
        try await wait { source.begun == 1 }
        source.value = 1
        var seen: [[Int]] = []
        let others = (0..<3).map { _ in
            Task {
                await rereading.again()
                seen.append(source.read)
            }
        }
        try await Task.sleep(for: .milliseconds(20))
        #expect(seen.isEmpty && source.begun == 1, "one after the other")
        source.allow()
        await first.value
        try await wait { source.begun == 2 }
        #expect(seen.isEmpty, "what was read before is of no use to them")
        source.allow()
        for other in others { await other.value }
        #expect(seen == Array(repeating: [0, 1], count: 3) && source.begun == 2)
    }

    @Test func `nobody waits for what others ask for later`() async throws {
        let source = Source()
        let rereading = Rereading { await source.look() }
        let first = Task { await rereading.again() }
        try await wait { source.begun == 1 }
        let second = Task { await rereading.again() }
        source.allow()
        await first.value
        try await wait { source.begun == 2 }
        let third = Task { await rereading.again() }
        source.allow()
        await second.value
        try await wait { source.begun == 3 }
        source.allow()
        await third.value
        #expect(source.read.count == 3)
    }
}

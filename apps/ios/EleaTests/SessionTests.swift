import EleaEngine
import Foundation
import Testing

@testable import Elea

@MainActor
struct SessionTests {
    private func session(_ engine: FakeEngine) -> Session {
        Session(device: "Anna’s iPhone") { engine.opened(for: $0) }
    }

    /// Lets what was told on another thread arrive.
    private func wait(until isTrue: () -> Bool) async throws {
        for _ in 0..<500 where !isTrue() { try await Task.sleep(for: .milliseconds(10)) }
        #expect(isTrue())
    }

    @Test func `starts with the account of before and brings its library up to date`() async {
        let engine = FakeEngine(.init(account: FakeEngine.anna, photos: [.sample(1), .sample(2)]))
        let session = session(engine)
        #expect(session.state == .starting)
        await session.start()
        #expect(session.state == .signedIn(FakeEngine.anna))
        #expect(session.library.timeline?.photos.count == 2)
        #expect(engine.now.refreshes == 1)
        await session.start()
        #expect(engine.now.refreshes == 1)
    }

    @Test func `a library that does not open can be tried again`() async {
        let engine = FakeEngine()
        let tries = Counter()
        let session = Session(device: "") { listener in
            if tries.next() == 1 { throw Problem.Failed(details: "locked") }
            return engine.opened(for: listener)
        }
        await session.start()
        #expect(session.state == .broken(.Failed(details: "locked")))
        await session.start()
        #expect(session.state == .signedOut)
    }

    @Test func `signs in under the name of the device and out again`() async throws {
        let engine = FakeEngine()
        let session = session(engine)
        await session.start()
        #expect(session.state == .signedOut)

        engine.change { $0.problem = .WrongCredentials }
        await #expect(throws: Problem.WrongCredentials) {
            try await session.signIn(server: "https://photos.example.com/", username: "anna", password: "x")
        }
        #expect(session.state == .signedOut)

        engine.change { $0.problem = nil }
        try await session.signIn(server: "https://photos.example.com/", username: "anna", password: "x")
        #expect(session.state == .signedIn(FakeEngine.anna))
        #expect(engine.now.devices == ["Anna’s iPhone"])

        engine.change { $0.problem = .Unreachable }
        await #expect(throws: Problem.Unreachable) { try await session.signOut() }
        #expect(session.state == .signedIn(FakeEngine.anna))
        engine.change { $0.problem = nil }
        try await session.signOut()
        #expect(session.state == .signedOut)
    }

    @Test func `follows what the engine tells`() async throws {
        let engine = FakeEngine(.init(account: FakeEngine.anna))
        let session = session(engine)
        await session.start()

        engine.tell(.refreshStarted)
        try await wait { session.library.isRefreshing }
        engine.change { $0.photos = [.sample(1)] }
        engine.tell(.libraryChanged)
        try await wait { session.library.timeline?.photos.count == 1 }
        engine.tell(.refreshFailed(problem: .Unreachable))
        try await wait { session.library.problem == .Unreachable }
        #expect(!session.library.isRefreshing)
        engine.tell(.refreshStarted)
        try await wait { session.library.isRefreshing }
        #expect(session.library.problem == .Unreachable, "it stays until one succeeds")
        #expect(!session.library.isComplete)
        engine.tell(.refreshFinished)
        try await wait { session.library.problem == nil }
        try await wait { session.library.isComplete }

        var expired = FakeEngine.anna
        expired.isExpired = true
        engine.change { [expired] in $0.account = expired }
        engine.tell(.accountChanged)
        try await wait { session.state == .expired(expired) }
        #expect(!session.library.isComplete)
    }

    @Test(arguments: [(TaskPriority.utility, QOS_CLASS_UTILITY), (.userInitiated, QOS_CLASS_USER_INITIATED)])
    func `works no harder than the one who asks`(priority: TaskPriority, expected: qos_class_t) async throws {
        let done = AsyncStream.makeStream(of: UInt32.self)
        // Not awaited, which would lend it the priority of this test.
        Task.detached(priority: priority) {
            if let found = try? await blocking({ qos_class_self().rawValue }) { done.continuation.yield(found) }
            done.continuation.finish()
        }
        var found = done.stream.makeAsyncIterator()
        #expect(await found.next() == expected.rawValue)
    }

    @Test func `reads the photos fewer times than it is told of changes`() async throws {
        let engine = FakeEngine(.init(account: FakeEngine.anna))
        let session = session(engine)
        await session.start()
        for key in 1...200 {
            engine.change { $0.photos.append(.sample(Int64(key))) }
            engine.tell(.libraryChanged)
        }
        try await wait { session.library.timeline?.photos.count == 200 }
        #expect(engine.now.readings < 200)
    }

    @Test func `asks before it loses changes`() async {
        let engine = FakeEngine(.init(account: FakeEngine.anna, unsent: 2))
        let session = session(engine)
        await session.start()
        let leaving = Leaving()
        await leaving.ask(session)
        #expect(leaving.isAsking)
        #expect(leaving.unsent == 2)
        #expect(session.state == .signedIn(FakeEngine.anna))

        engine.change { $0.problem = .Unreachable }
        await leaving.leave(session)
        #expect(leaving.problem == .Unreachable)
        engine.change { $0.problem = nil }
        await leaving.leave(session)
        #expect(leaving.problem == nil)
        #expect(session.state == .signedOut)
    }
}

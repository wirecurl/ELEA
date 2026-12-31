import EleaEngine
import Foundation
import Synchronization

/// Answers as it is told, in place of the library in Rust.
nonisolated final class FakeEngine: EngineProtocol {
    struct Answers {
        var account: Account?
        /// What the next request to the server fails with.
        var problem: Problem?
        var photoCount: UInt32 = 0
        var unsent: UInt32 = 0
        var refreshes = 0
        var devices: [String] = []
        /// Of the page to sign in on; the sign-in waits until it is cancelled.
        var page: String?
    }

    static let anna = Account(server: "https://photos.example.com/", name: "Anna", username: "anna", isExpired: false)

    private let answers: Mutex<Answers>
    private let listener = Mutex<(any Listener)?>(nil)
    private let cancelled = DispatchSemaphore(value: 0)

    init(_ answers: Answers = Answers()) { self.answers = Mutex(answers) }

    var now: Answers { answers.withLock { $0 } }

    func change(_ change: (inout Answers) -> Void) { answers.withLock { change(&$0) } }

    func opened(for listener: any Listener) -> FakeEngine {
        self.listener.withLock { $0 = listener }
        return self
    }

    func tell(_ event: Event) { listener.withLock { $0 }?.heard(event: event) }

    func account() -> Account? { now.account }
    func refresh() { change { $0.refreshes += 1 } }
    func photoCount() throws -> UInt32 { now.photoCount }
    func unsentChanges() throws -> UInt32 { now.unsent }
    func checkServer(server: String) throws { try fail() }
    func cancelBrowserSignIn() { cancelled.signal() }

    func signIn(server: String, username: String, password: String, device: String) throws {
        try fail()
        change {
            $0.devices.append(device)
            $0.account = Account(server: server, name: "Anna", username: username, isExpired: false)
        }
    }

    func signInWithBrowser(server: String, device: String, done: String, refused: String, browser: any Browser) throws {
        try fail()
        if let page = now.page {
            browser.show(page: page)
            cancelled.wait()
            throw Problem.Cancelled
        }
        try signIn(server: server, username: "anna", password: "", device: device)
    }

    func signOut() throws {
        try fail()
        change { $0.account = nil }
    }

    private func fail() throws {
        if let problem = now.problem { throw problem }
    }
}

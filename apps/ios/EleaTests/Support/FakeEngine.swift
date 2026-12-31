import EleaEngine
import Foundation
import Synchronization

/// Answers as it is told, in place of the library in Rust.
nonisolated final class FakeEngine: EngineProtocol {
    struct Answers {
        var account: Account?
        /// What the next request to the server fails with.
        var problem: Problem?
        var photos: [Photo] = []
        var readings = 0
        var pictures: [Int64: Picture] = [:]
        var favorites: [Int64: Bool] = [:]
        var trashed: [Int64] = []
        var details: PhotoDetails?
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
    /// The tests of the backup bring one of their own.
    func backup() -> PhoneBackup { PhoneBackup(noHandle: .init()) }
    func refresh() { change { $0.refreshes += 1 } }
    func photos() throws -> [Photo] {
        change { $0.readings += 1 }
        return now.photos
    }
    func keptPicture(key: Int64, size: PictureSize) throws -> Picture? { nil }
    func setVideoCodecs(codecs: String) {}
    func videoAddress(key: Int64) throws -> String { "http://127.0.0.1:9/video/\(key)" }
    func motionAddress(key: Int64) throws -> String? { nil }

    func picture(key: Int64, size: PictureSize) throws -> Picture {
        try fail()
        guard let picture = now.pictures[key] else { throw Problem.Failed(details: "no picture") }
        return picture
    }

    func details(key: Int64) throws -> PhotoDetails {
        try fail()
        guard let details = now.details else { throw Problem.Failed(details: "no details") }
        return details
    }

    func setFavorite(keys: [Int64], isFavorite: Bool) throws {
        try fail()
        change { answers in for key in keys { answers.favorites[key] = isFavorite } }
    }

    func trash(keys: [Int64]) throws {
        try fail()
        change { $0.trashed += keys }
    }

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

import EleaEngine
import Foundation
import Observation
import UIKit

/// Who is signed in on this device, and the library that is kept for them.
@Observable
final class Session {
    enum State: Equatable {
        case starting
        /// The library on this device does not open.
        case broken(Problem)
        case signedOut
        /// The server signed the device out. What is stored waits for the next sign-in.
        case expired(Account)
        case signedIn(Account)
    }

    private(set) var state = State.starting
    let library = LibraryState()

    @ObservationIgnored private var engine: (any EngineProtocol)?
    @ObservationIgnored private let open: @Sendable (any Listener) throws -> any EngineProtocol
    @ObservationIgnored private let device: String
    @ObservationIgnored private var starting: Task<Void, Never>?
    @ObservationIgnored private var isTimelineStale = false
    @ObservationIgnored private var isReadingTimeline = false

    init(
        device: String = UIDevice.current.name,
        open: @escaping @Sendable (any Listener) throws -> any EngineProtocol = openEngine
    ) {
        self.device = device
        self.open = open
    }

    /// Opens the library, once for all who ask: the window, and the system when it wakes the app without one.
    func start() async {
        if let starting { return await starting.value }
        guard engine == nil else { return }
        let task = Task { await openLibrary() }
        starting = task
        await task.value
        starting = nil
    }

    private func openLibrary() async {
        state = .starting
        let (events, heard) = AsyncStream.makeStream(of: Event.self)
        let open = open
        do throws(Problem) {
            engine = try await blocking { try open(Ear(events: heard)) }
        } catch {
            state = .broken(error)
            return
        }
        Task { [weak self] in
            for await event in events { self?.hear(event) }
        }
        readAccount()
        await readTimeline()
        refresh()
    }

    func refresh() {
        engine?.refresh()
    }

    /// Whether somebody can sign in at `server`, as they typed it.
    func check(server: String) async throws(Problem) {
        let engine = try opened
        try await blocking { try engine.checkServer(server: server) }
    }

    func signIn(server: String, username: String, password: String) async throws(Problem) {
        let engine = try opened
        let device = device
        try await blocking { try engine.signIn(server: server, username: username, password: password, device: device) }
        readAccount()
    }

    /// Shows the server's own page to sign in on in `browser`.
    func signIn(server: String, with browser: any Browser) async throws(Problem) {
        let engine = try opened
        let device = device
        let done = String(localized: .browserPageDone(Product.name))
        let refused = String(localized: .browserPageRefused(Product.name))
        try await blocking {
            try engine.signInWithBrowser(server: server, device: device, done: done, refused: refused, browser: browser)
        }
        readAccount()
    }

    func cancelBrowserSignIn() {
        engine?.cancelBrowserSignIn()
    }

    /// Fails when the server has to hear of it and cannot; then everything stays.
    func signOut() async throws(Problem) {
        let engine = try opened
        try await blocking { try engine.signOut() }
        readAccount()
    }

    /// How many changes the server has yet to hear of, which signing out would lose.
    func unsentChanges() async throws(Problem) -> Int {
        let engine = try opened
        return Int(try await blocking { try engine.unsentChanges() })
    }

    var opened: any EngineProtocol {
        get throws(Problem) {
            guard let engine else { throw .Failed(details: "the library is not open") }
            return engine
        }
    }

    private func hear(_ event: Event) {
        switch event {
        case .accountChanged:
            readAccount()
            Task { await readTimeline() }
        // While much arrives this is told more often than all of it can be read.
        case .libraryChanged: Task { await readTimeline() }
        case .refreshStarted: library.refreshStarted()
        case .refreshFinished: library.refreshEnded(problem: nil)
        case .refreshFailed(let problem): library.refreshEnded(problem: problem)
        }
    }

    private func readAccount() {
        guard let engine else { return }
        let read: State =
            switch engine.account() {
            case nil: .signedOut
            case let account? where account.isExpired: .expired(account)
            case let account?: .signedIn(account)
            }
        if read != state { state = read }
    }

    /// Reads the photos once more if that is asked for while they are being read, and not once for each time.
    private func readTimeline() async {
        isTimelineStale = true
        guard let engine, !isReadingTimeline else { return }
        isReadingTimeline = true
        defer { isReadingTimeline = false }
        while isTimelineStale {
            isTimelineStale = false
            // What was shown before stays where the store does not answer.
            guard let timeline = try? await blocking({ Timeline(try engine.photos()) }) else { continue }
            if timeline != library.timeline { library.timeline = timeline }
        }
    }
}

/// What the library on this device has, and whether it is being brought up to date.
@Observable
final class LibraryState {
    /// Nil until it was read for the first time.
    fileprivate(set) var timeline: Timeline?
    private(set) var isRefreshing = false
    private(set) var problem: Problem?

    fileprivate func refreshStarted() {
        isRefreshing = true
    }

    fileprivate func refreshEnded(problem: Problem?) {
        isRefreshing = false
        self.problem = problem
    }
}

/// Brings events from the engine's threads to the session, in their order.
private nonisolated final class Ear: Listener {
    private let events: AsyncStream<Event>.Continuation

    init(events: AsyncStream<Event>.Continuation) { self.events = events }

    func heard(event: Event) { events.yield(event) }
}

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
    let notices = Notices()
    let recentSearches: RecentSearches
    /// Counts how often the presets of the person were others than before.
    private(set) var presetChanges = 0
    @ObservationIgnored private(set) lazy var albums = Albums { [weak self] in self?.engine }
    @ObservationIgnored private(set) lazy var people = People { [weak self] in self?.engine }

    @ObservationIgnored private var engine: (any EngineProtocol)?
    @ObservationIgnored private let open: @Sendable (any Listener) throws -> any EngineProtocol
    @ObservationIgnored private let device: String
    @ObservationIgnored private var starting: Task<Void, Never>?
    @ObservationIgnored private weak var search: OpenSearch?
    @ObservationIgnored private lazy var timeline = Rereading { [weak self] in await self?.readTimeline() }

    init(
        device: String = UIDevice.current.name,
        recentSearches: RecentSearches = RecentSearches(),
        open: @escaping @Sendable (any Listener) throws -> any EngineProtocol = openEngine
    ) {
        self.device = device
        self.recentSearches = recentSearches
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
        await timeline.again()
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
            reread()
        // While much arrives this is told more often than all of it can be read.
        case .libraryChanged: reread()
        case .changeRefused(let problem): notices.tell(problem.message)
        case .albumRead(let album, let problem): albums.heard(of: album, problem)
        case .refreshStarted: library.refreshStarted()
        case .refreshFinished:
            library.refreshEnded(problem: nil)
            search?.refreshEnded()
            if !library.isComplete { Task { await timeline.again() } }
        case .refreshFailed(let problem): library.refreshEnded(problem: problem)
        case .presetsChanged: presetChanges += 1
        }
    }

    private func readAccount() {
        guard let engine else { return }
        let account = engine.account()
        recentSearches.belong(to: account)
        let read: State =
            switch account {
            case nil: .signedOut
            case let account? where account.isExpired: .expired(account)
            case let account?: .signedIn(account)
            }
        guard read != state else { return }
        state = read
        if case .signedIn = read { return }
        library.forget()
        people.forget()
    }

    private func reread() {
        Task { await timeline.again() }
        Task { await albums.reread() }
        Task { await people.reread() }
        if let search { Task { await search.reread() } }
    }

    /// A search to look for photos with, one at a time.
    func openSearch() throws(Problem) -> OpenSearch {
        let search = OpenSearch(engine: try opened)
        self.search = search
        Task { await search.reread() }
        return search
    }

    private func readTimeline() async {
        let isSynced = library.isSynced
        // What was shown before stays where the store does not answer.
        guard let engine, let timeline = try? await blocking({ Timeline(try engine.photos(scope: .library)) }) else { return }
        if timeline != library.timeline { library.timeline = timeline }
        if isSynced, !library.isComplete { library.isComplete = true }
    }
}

/// What the library on this device has, and whether it is being brought up to date.
@Observable
final class LibraryState: PhotoSet {
    fileprivate(set) var timeline: Timeline?
    var scope: PhotoScope { .library }
    private(set) var isRefreshing = false
    /// Why the last attempt failed, until one succeeds.
    private(set) var problem: Problem?
    /// Whether the `timeline` has all the server had once since the person signed in or the app started.
    fileprivate(set) var isComplete = false
    @ObservationIgnored fileprivate private(set) var isSynced = false

    fileprivate func refreshStarted() {
        isRefreshing = true
    }

    fileprivate func refreshEnded(problem: Problem?) {
        isRefreshing = false
        self.problem = problem
        if problem == nil { isSynced = true }
    }

    fileprivate func forget() {
        problem = nil
        isSynced = false
        isComplete = false
    }
}

/// Brings events from the engine's threads to the session, in their order.
private nonisolated final class Ear: Listener {
    private let events: AsyncStream<Event>.Continuation

    init(events: AsyncStream<Event>.Continuation) { self.events = events }

    func heard(event: Event) { events.yield(event) }
}

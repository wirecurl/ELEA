import EleaEngine
import Foundation
import Observation

/// One search at a time and what it finds, kept up to date for as long as somebody holds on to it.
@Observable
final class OpenSearch: PhotoSet {
    /// How many results are asked for first, and from then on at once: the most the server gives at a time.
    private static let few: UInt32 = 100
    private static let many: UInt32 = 500
    /// How many photos before the last one the next ones are asked for.
    private static let ahead = 60

    /// Why there are no photos to see.
    enum Absence: Equatable {
        case loading
        case failure(Problem)
        /// All that was found has yet to arrive on this device.
        case unknown
        case nothing
    }

    private(set) var text = ""
    private(set) var filters = SearchFilters()
    private(set) var timeline: Timeline?
    /// How many of the results have yet to arrive on this device.
    private(set) var unknown = 0
    /// The server is being asked.
    private(set) var isAsking = false
    /// Why there are no results, or no more of them.
    private(set) var problem: Problem?
    /// What there is to narrow a search to.
    private(set) var offers: SearchOffers?
    /// The last photo so far is on the screen.
    private(set) var isAtEnd = false
    private var results: SearchResults?
    private var texts: [Int64: [FoundText]] = [:]

    @ObservationIgnored private let engine: any EngineProtocol
    /// What the engine knows the search by; nil before the first one.
    @ObservationIgnored private var id: String?
    @ObservationIgnored private var wanted: UInt32 = 0
    /// The last photo that was looked at, by its place.
    @ObservationIgnored private var reached = 0
    /// What is unknown was sent for.
    @ObservationIgnored private var hasRefreshed = false
    @ObservationIgnored private var asking: Task<Void, Never>?
    @ObservationIgnored private lazy var rereading = Rereading { [weak self] in await self?.read() }

    init(engine: any EngineProtocol) { self.engine = engine }

    isolated deinit { asking?.cancel() }

    var scope: PhotoScope { .search(id: id ?? "") }

    /// Whether there is anything to look for.
    var isSet: Bool { !text.isEmpty || filters.isSet }

    /// Whether the server has more results than were asked for. What passes the filters alone is known here.
    var hasMore: Bool { results.map { $0.total > wanted } ?? false }

    /// Nil while there are photos, and for the moment in which this device looks by itself.
    var absence: Absence? {
        guard isSet, timeline?.isEmpty != false else { return nil }
        if let problem { return .failure(problem) }
        if timeline == nil { return text.isEmpty ? nil : .loading }
        if unknown > 0 { return .unknown }
        return isAsking || hasMore ? .loading : .nothing
    }

    /// How many there are, as far as that is known.
    var count: Int? {
        guard let timeline else { return nil }
        return hasMore ? results.map { Int($0.total) } : timeline.photos.count + unknown
    }

    /// Whether the server looked at more than what is written.
    var pictures: PictureSearch { results?.pictures ?? .searched }

    func texts(of key: Int64) -> [FoundText] { texts[key] ?? [] }

    /// Searches for something else, or once more for the same.
    func ask(for text: String, _ filters: SearchFilters) {
        let (text, filters) = (text.trimmingCharacters(in: .whitespacesAndNewlines), filters.settled)
        guard text != self.text || filters != self.filters || problem != nil else { return again() }
        asking?.cancel()
        (self.text, self.filters) = (text, filters)
        (timeline, results, texts, unknown) = (nil, nil, [:], 0)
        (id, problem, isAsking, wanted, reached, hasRefreshed) = (nil, nil, false, 0, 0, false)
        guard isSet else { return }
        do {
            id = try engine.searchId(search: filters.search(for: text))
        } catch {
            problem = error as? Problem ?? .Failed(details: error.localizedDescription)
            return
        }
        if text.isEmpty {
            Task { await reread() }
        } else {
            request(Self.few)
        }
    }

    /// Asks the server again for what it found; that stays until the answer is there.
    func again() {
        if results != nil { request(wanted) }
    }

    /// Asks again for what could not be had.
    func retry() {
        if problem != nil { request(max(wanted, Self.few)) }
    }

    /// The photos up to this place are looked at.
    func reach(_ place: Int) {
        reached = place
        let isAtEnd = place >= timeline?.photos.count ?? 0
        if isAtEnd != self.isAtEnd { self.isAtEnd = isAtEnd }
        askAhead()
    }

    func reread() async { await rereading.again() }

    /// The server could be reached just now.
    func refreshEnded() {
        if problem?.isOffline == true { retry() }
    }

    private func askAhead() {
        // Those on their way here are to be seen first.
        let left = (timeline?.photos.count ?? 0) + unknown - reached
        guard hasMore, !isAsking, problem == nil, left < Self.ahead else { return }
        request(wanted < Self.many ? Self.many : wanted + Self.many)
    }

    private func request(_ wanted: UInt32) {
        guard let id else { return }
        asking?.cancel()
        problem = nil
        isAsking = true
        asking = Task { [weak self, engine] in
            let answer: Result<SearchResults, Problem>
            do throws(Problem) {
                answer = .success(try await blocking { try engine.search(id: id, wanted: wanted) })
            } catch {
                answer = .failure(error)
            }
            guard !Task.isCancelled else { return }
            await self?.heard(answer, wanted: wanted)
        }
    }

    private func heard(_ answer: Result<SearchResults, Problem>, wanted: UInt32) async {
        switch answer {
        case .success(let results):
            let id = id
            self.wanted = wanted
            self.results = results
            texts = Dictionary(grouping: results.texts, by: \.key)
            await reread()
            // Another search may have begun meanwhile.
            guard id == self.id, !Task.isCancelled else { return }
            isAsking = false
            askAhead()
        case .failure(let problem):
            self.problem = problem
            isAsking = false
        }
    }

    private func read() async {
        let (engine, id, isByText) = (engine, id, !text.isEmpty)
        if let offers = try? await blocking({ try engine.searchOffers() }), offers != self.offers { self.offers = offers }
        // Whoever left the shared library could not take back what they chose of it.
        if offers?.hasSharedLibrary == false, filters.library != .all { return ask(for: text, filters.within(.all)) }
        // Before the server answered, what is here is of another time.
        guard let id, !isByText || results != nil else { return }
        let read = try? await blocking {
            let photos = try engine.photos(scope: .search(id: id))
            return (Timeline(photos, hasMonths: !isByText), isByText ? try engine.unknownResults(id: id) : 0)
        }
        // What was shown before stays where the store does not answer.
        guard let (timeline, unknown) = read, id == self.id else { return }
        if timeline != self.timeline { self.timeline = timeline }
        if self.unknown != Int(unknown) { self.unknown = Int(unknown) }
        if unknown > 0, !hasRefreshed {
            hasRefreshed = true
            engine.refresh()
        }
    }
}

nonisolated extension String {
    /// Its beginning of at most so many characters as the server counts them, without a part of what is read as one.
    func prefix(ofScalars most: Int) -> String {
        var left = most
        return String(
            prefix {
                left -= $0.unicodeScalars.count
                return left >= 0
            }
        )
    }
}

extension Problem {
    /// Whether it goes by itself once the server can be reached.
    fileprivate var isOffline: Bool {
        switch self {
        case .Unreachable, .UnreachableNearby, .TimedOut: true
        default: false
        }
    }
}

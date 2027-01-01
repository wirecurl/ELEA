import EleaEngine
import Foundation
import Testing

@testable import Elea

@MainActor
final class SearchTests {
    /// Of this test alone, since they run at once.
    private let suite = "SearchTests " + UUID().uuidString
    private let defaults: UserDefaults

    init() throws {
        defaults = try #require(UserDefaults(suiteName: suite))
    }

    isolated deinit { defaults.removePersistentDomain(forName: suite) }

    private func session(_ answers: FakeEngine.Answers = .init()) async -> (session: Session, engine: FakeEngine) {
        var answers = answers
        answers.account = FakeEngine.anna
        let engine = FakeEngine(answers)
        let session = Session(device: "", recentSearches: RecentSearches(defaults: defaults)) { engine.opened(for: $0) }
        await session.start()
        return (session, engine)
    }

    private func wait(until isTrue: () -> Bool) async throws {
        for _ in 0..<500 where !isTrue() { try await Task.sleep(for: .milliseconds(10)) }
        #expect(isTrue())
    }

    private func photos(_ count: Int64) -> [Photo] { (0..<count).map { .sample($0) } }
    private func results(_ total: UInt32, texts: [FoundText] = [], pictures: PictureSearch = .searched) -> SearchResults {
        SearchResults(total: total, texts: texts, pictures: pictures)
    }

    @Test func `shows what the server finds for a text`() async throws {
        let text = FoundText(
            key: 1,
            source: .photo,
            parts: [TextPart(text: "to the ", isFound: false), TextPart(text: "lake", isFound: true)]
        )
        let (session, engine) = await session(.init(found: photos(2), results: results(2, texts: [text], pictures: .disabled)))
        let search = try session.openSearch()
        #expect(search.absence == nil && search.count == nil)
        search.ask(for: "  lake ", SearchFilters())
        #expect(search.text == "lake" && search.absence == .loading && search.isAsking)
        try await wait { !search.isAsking }
        #expect(search.timeline?.photos.count == 2 && search.timeline?.hasMonths == false, "the best first, not by month")
        #expect(search.count == 2 && search.absence == nil && search.pictures == .disabled && !search.hasMore)
        #expect(search.texts(of: 1) == [text] && search.texts(of: 0).isEmpty)
        #expect(String(text.line.characters) == String(localized: .searchFoundText("to the lake")))
        #expect(text.line.runs.contains { $0.inlinePresentationIntent == .stronglyEmphasized })
        #expect(engine.now.wanted == [100])
    }

    @Test func `filters alone need no server`() async throws {
        let (session, engine) = await session(.init(problem: .Unreachable, found: photos(3)))
        let search = try session.openSearch()
        var filters = SearchFilters()
        filters.isFavorite = true
        search.ask(for: " ", filters)
        #expect(search.absence == nil, "this takes too short for a word about it")
        try await wait { search.timeline != nil }
        #expect(search.timeline?.hasMonths == true && search.count == 3 && !search.isAsking && engine.now.wanted.isEmpty)
        engine.change { $0.found = [] }
        engine.tell(.libraryChanged)
        try await wait { search.absence == .nothing }
        search.ask(for: "", SearchFilters())
        #expect(!search.isSet && search.timeline == nil && search.absence == nil)
    }

    @Test func `how many keywords have to match says nothing of fewer than two`() async throws {
        let (session, _) = await session(.init())
        let search = try session.openSearch()
        var filters = SearchFilters()
        filters.labels = LabelFilter(keywords: ["one", "two"], isAnyKeyword: true)
        search.ask(for: "", filters)
        #expect(search.filters == filters)
        filters.labels.keywords = ["one"]
        search.ask(for: "", filters)
        #expect(search.filters.labels == LabelFilter(keywords: ["one"]))
        try await wait { search.absence == .nothing }
        filters.labels.keywords = []
        search.ask(for: "", filters)
        #expect(!search.filters.isSet && !search.isSet && search.absence == nil)
    }

    @Test(arguments: [("lake", 4, "lake"), ("lake", 3, "lak"), ("a👨‍👩‍👧b", 6, "a👨‍👩‍👧"), ("a👨‍👩‍👧b", 5, "a"), ("👨‍👩‍👧", 0, "")])
    func `cuts a text as the server counts it, but nothing that is read as one`(text: String, most: Int, cut: String) {
        #expect(text.prefix(ofScalars: most) == cut)
    }

    @Test func `asks for more before the end is reached`() async throws {
        let (session, engine) = await session(.init(found: photos(100), results: results(1_200)))
        let search = try session.openSearch()
        search.ask(for: "lake", SearchFilters())
        try await wait { !search.isAsking }
        #expect(search.count == 1_200 && search.hasMore)
        search.reach(40)
        #expect(!search.isAsking)
        engine.change { $0.found = photos(500) }
        search.reach(41)
        #expect(search.isAsking && search.absence == nil, "what is there stays")
        try await wait { !search.isAsking }
        #expect(engine.now.wanted == [100, 500] && !search.isAtEnd)
        engine.change { $0.found = photos(1_000) }
        search.reach(500)
        #expect(search.isAtEnd)
        try await wait { !search.isAsking }
        engine.change { $0.found = photos(1_200) }
        search.reach(1_000)
        try await wait { !search.isAsking }
        search.reach(1_200)
        #expect(engine.now.wanted == [100, 500, 1_000, 1_500] && !search.hasMore && !search.isAsking)
    }

    @Test func `goes on by itself where little of what was found is left here`() async throws {
        let (session, engine) = await session(.init(found: photos(10), results: results(700)))
        let search = try session.openSearch()
        search.ask(for: "lake", SearchFilters())
        try await wait { !search.hasMore && !search.isAsking }
        #expect(engine.now.wanted == [100, 500, 1_000] && search.count == 10)
    }

    @Test func `asks for no more than it needs while the library changes`() async throws {
        let (session, engine) = await session(.init(found: photos(100), results: results(1_200)))
        for _ in 0..<30 {
            let search = try session.openSearch()
            search.ask(for: "lake", SearchFilters())
            for _ in 0..<100 where search.isAsking {
                engine.tell(.libraryChanged)
                await Task.yield()
            }
            try await wait { !search.isAsking }
        }
        #expect(engine.now.wanted == Array(repeating: 100, count: 30))
    }

    @Test func `says what has yet to arrive and sends for it once`() async throws {
        let (session, engine) = await session(.init(results: results(100), unknown: 100))
        let search = try session.openSearch()
        let before = engine.now.refreshes
        search.ask(for: "lake", SearchFilters())
        try await wait { search.absence == .unknown }
        #expect(search.unknown == 100 && search.count == 100)
        engine.change { ($0.found, $0.unknown) = ([.sample(1)], 99) }
        engine.tell(.libraryChanged)
        try await wait { search.timeline?.photos.count == 1 }
        #expect(search.absence == nil && search.unknown == 99 && engine.now.refreshes == before + 1)
    }

    @Test func `tells why it found nothing and tries again once the server is back`() async throws {
        let (session, engine) = await session(.init(problem: .SearchNotReady, found: photos(1), results: results(1)))
        let search = try session.openSearch()
        search.ask(for: "lake", SearchFilters())
        try await wait { search.absence == .failure(.SearchNotReady) }
        engine.tell(.refreshFinished)
        try await wait { session.library.isComplete }
        #expect(engine.now.wanted == [100], "the server could be reached all along")

        engine.change { $0.problem = .Unreachable }
        search.retry()
        try await wait { search.absence == .failure(.Unreachable) }
        engine.change { $0.problem = nil }
        engine.tell(.refreshFinished)
        try await wait { search.timeline?.photos.count == 1 }
        #expect(search.problem == nil && engine.now.wanted == [100, 100, 100])
    }

    @Test func `keeps what it has where more fails`() async throws {
        let (session, engine) = await session(.init(found: photos(100), results: results(300)))
        let search = try session.openSearch()
        search.ask(for: "lake", SearchFilters())
        try await wait { !search.isAsking }
        engine.change { $0.problem = .TimedOut }
        search.reach(100)
        try await wait { search.problem == .TimedOut }
        #expect(search.absence == nil && search.timeline?.photos.count == 100)
        search.reach(99)
        #expect(!search.isAsking, "not by itself after that")
        engine.change { $0.problem = nil }
        search.retry()
        try await wait { !search.isAsking && search.problem == nil }
    }

    @Test func `the same text asks again and another forgets what was found`() async throws {
        let (session, engine) = await session(.init(found: photos(2), results: results(2)))
        let search = try session.openSearch()
        search.ask(for: "lake", SearchFilters())
        try await wait { !search.isAsking }
        search.ask(for: "lake", SearchFilters())
        #expect(search.isAsking && search.timeline?.photos.count == 2)
        try await wait { !search.isAsking }
        #expect(engine.now.wanted == [100, 100])
        let scope = search.scope
        search.ask(for: "sea", SearchFilters())
        #expect(search.timeline == nil && search.scope != scope && search.album == nil)
        try await wait { !search.isAsking }
        search.ask(for: "", SearchFilters())
        #expect(!search.isSet && search.timeline == nil && !search.isAsking)
    }

    @Test func `lets go of the library somebody left`() async throws {
        let (session, engine) = await session(
            .init(offers: .init(hasSharedLibrary: true, hasCollections: true, hasContents: true, hasLabels: true))
        )
        let search = try session.openSearch()
        var filters = SearchFilters().within(.shared)
        filters.isFavorite = true
        filters.people = [.sample("a", isShared: true)]
        search.ask(for: "", filters)
        try await wait { search.timeline != nil && search.offers?.hasSharedLibrary == true }
        #expect(search.filters == filters)
        engine.change { $0.offers.hasSharedLibrary = false }
        engine.tell(.libraryChanged)
        try await wait { search.filters.library == .all }
        #expect(search.filters.people.isEmpty && search.filters.isFavorite)
        try await wait { search.timeline != nil }
    }

    @Test func `says to the engine what was chosen`() throws {
        var filters = SearchFilters()
        #expect(!filters.isSet)
        filters.people = [.sample("a"), .sample("b")]
        filters.place = .basel
        filters.from = Date(clock: -86_400)
        filters.to = Date(clock: 86_400 * 2 + 5)
        filters.labels = LabelFilter(stars: 3, keywords: ["one"], isAnyKeyword: true)
        let search = filters.search(for: "lake")
        #expect(search.text == "lake" && search.people == ["a", "b"] && search.place == 7)
        #expect(search.from == -1 && search.to == 2 && search.stars == 3)
        filters.labels.keywords.append("two")
        #expect(filters.settled == filters && filters.search(for: "").isAnyKeyword)
        let within = filters.within(.shared)
        #expect(within.library == .shared && within.people.isEmpty && within.place == nil && within.labels == filters.labels)
    }

    @Test func `tells which filter was chosen, and of none that was taken back`() {
        let choices: [(SearchFilters.Part, (inout SearchFilters) -> Void)] = [
            (.photos, { $0.kind = .photo }),
            (.videos, { $0.kind = .video }),
            (.collection, { $0.collection = .screenshots }),
            (.favorites, { $0.isFavorite = true }),
            (.archived, { $0.isArchived = true }),
            (.people, { $0.people = [.sample("ada")] }),
            (.people, { $0.people.append(.sample("bo")) }),
            (.dates, { $0.from = Date(clock: 0) }),
            (.dates, { $0.to = Date(clock: 0) }),
            (.stars, { $0.labels.stars = 3 }),
            (.stars, { ($0.labels.stars, $0.labels.isUnrated) = (nil, true) }),
            (.keywords, { $0.labels.keywords = ["Beach", "Sea"] }),
            (.keywords, { $0.labels.isAnyKeyword = true }),
            (.library(.shared), { $0.library = .shared }),
        ]
        var filters = SearchFilters()
        for (part, choose) in choices {
            let before = filters
            choose(&filters)
            #expect(filters.chosen(since: before) == part)
            #expect(filters.chosen(since: filters) == nil)
        }
        #expect(SearchFilters().chosen(since: filters) == nil)
    }

    @Test func `words the days that are asked for`() {
        var filters = SearchFilters()
        #expect(filters.days == nil)
        let day = Date(clock: 1_798_137_000)
        let name = day.formatted(.clock.day().month(.abbreviated).year())
        filters.from = day
        #expect(filters.days == String(localized: .searchDatesFrom(name)))
        filters.to = day
        #expect(filters.days == name)
        filters.from = nil
        #expect(filters.days == String(localized: .searchDatesTo(name)))
    }

    @Test func `remembers searches for one person only`() {
        let recent = RecentSearches(defaults: defaults)
        recent.belong(to: FakeEngine.anna)
        for number in 0..<25 { recent.remember("\(number)") }
        recent.remember("10")
        #expect(recent.texts.count == 20 && recent.texts.first == "10" && recent.texts.filter { $0 == "10" }.count == 1)
        recent.forget("10")
        #expect(recent.texts.first == "24")

        let later = RecentSearches(defaults: defaults)
        var anna = FakeEngine.anna
        anna.isExpired = true
        later.belong(to: anna)
        #expect(later.texts.first == "24", "they wait for who signs in again")
        later.belong(to: Account(server: anna.server, name: "Ben", username: "ben", isExpired: false))
        #expect(later.texts.isEmpty && RecentSearches(defaults: defaults).texts.isEmpty)
    }

    @Test func `forgets them on signing out`() async throws {
        let (session, _) = await session()
        session.recentSearches.remember("lake")
        try await session.signOut()
        #expect(session.recentSearches.texts.isEmpty && defaults.stringArray(forKey: "recentSearches") == [])
    }

    @Test func `offers people with a name, and with one chosen those of the same library`() async throws {
        let people: [Person] = [
            .sample("b", name: "Bo"), .sample("x", name: ""), .sample("c", name: "Cleo", isShared: true), .sample("a", name: "ada"),
        ]
        let (session, _) = await session(.init(people: people))
        let named = try await session.namedPeople(in: .all)
        #expect(named.map(\.id) == ["a", "b", "c"])
        #expect(named.askable(beside: []).count == 3)
        #expect(named.askable(beside: [people[2]]).map(\.id) == ["c"])
    }

    @Test func `offers nobody who is hidden, unless they are chosen already`() {
        let (ada, bo) = (Person.sample("a"), Person.sample("b", name: "Bo", isHidden: true))
        #expect([ada, bo].askable(beside: []) == [ada])
        #expect([ada, bo].askable(beside: [ada]) == [ada])
        #expect([ada, bo].askable(beside: [bo]) == [ada, bo])
    }

    @Test func `finds a place by either language`() {
        let place = SearchPlace.basel.place
        for sought in ["", " basel ", "stadt", "city", "Schweiz", "switzer"] { #expect(place.isCalled(sought), "\(sought)") }
        #expect(!place.isCalled("Bern"))
    }

    @Test func `offers what the server recognises only where it does`() {
        #expect(!PhotoCollection.offered(withContents: false, chosen: nil).contains(.receipts))
        #expect(PhotoCollection.offered(withContents: false, chosen: .receipts).contains(.receipts))
        #expect(PhotoCollection.offered(withContents: true, chosen: nil).count == 15)
    }
}

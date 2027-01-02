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
        var albums: [Album] = []
        var albumReadings = 0
        /// By the id of the album.
        var albumPhotos: [String: [Photo]] = [:]
        var orders: [String: AlbumOrder] = [:]
        /// How often each album is open.
        var open: [String: Int] = [:]
        var asked: [String] = []
        var undone: [String] = []
        /// What the stacks have besides.
        var stacked: [Int64] = []
        /// What every search finds.
        var found: [Photo] = []
        var results = SearchResults(total: 0, texts: [], pictures: .searched)
        var unknown: UInt32 = 0
        /// How many results the server was asked for each time.
        var wanted: [UInt32] = []
        var offers = SearchOffers(hasSharedLibrary: false, hasCollections: true, hasContents: true, hasLabels: true)
        var people: [Person] = []
        var status = PeopleStatus(isOn: true, isAdmin: false, questions: 0)
        var questions = PeopleQuestions(alike: [], faces: [])
        /// Of each photo.
        var faces: [Int64: [Face]] = [:]
        /// By the id of the person.
        var personPhotos: [String: [Photo]] = [:]
        /// What was said about people, in words.
        var said: [String] = []
        /// How far the edits are, of the photos that have one.
        var edits: [Int64: EditStatus] = [:]
        /// What comes of opening a photo in the editor.
        var openings: [Int64: Opening] = [:]
        /// How often the server is not ready for them yet.
        var makings = 0
        var looks = LookOffers(offers: [], later: 0)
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
    func photos(scope: PhotoScope) throws -> [Photo] {
        change { $0.readings += 1 }
        switch scope {
        case .library: return now.photos
        case .album(let id): return now.albumPhotos[id] ?? []
        case .search: return now.found
        case .person(let id): return now.personPhotos[id] ?? []
        }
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

    func details(key: Int64, album: String?) throws -> PhotoDetails {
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

    func albums() throws -> [Album] {
        change { $0.albumReadings += 1 }
        return now.albums
    }
    func openAlbum(album: String) {
        change {
            $0.open[album, default: 0] += 1
            $0.asked.append(album)
        }
    }
    func closeAlbum(album: String) { change { $0.open[album, default: 0] -= 1 } }
    func albumOrder(album: String) throws -> AlbumOrder { now.orders[album] ?? .oldest }
    func setAlbumOrder(album: String, order: AlbumOrder) throws {
        try fail()
        change { $0.orders[album] = order }
    }
    func createAlbum(name: String) throws -> String {
        try fail()
        change { $0.albums.append(.sample("new", name: name)) }
        return "new"
    }
    func renameAlbum(album: String, name: String) throws {
        try fail()
        change { answers in
            for index in answers.albums.indices where answers.albums[index].id == album { answers.albums[index].name = name }
        }
    }
    func deleteAlbum(album: String) throws {
        try fail()
        change { answers in answers.albums.removeAll { $0.id == album && $0.role == .owner } }
    }
    func leaveAlbum(album: String) throws {
        try fail()
        change { answers in answers.albums.removeAll { $0.id == album && $0.role != .owner } }
    }
    func addToAlbum(album: String, keys: [Int64]) throws -> AlbumChange {
        try fail()
        let there = now.albumPhotos[album, default: []].map(\.key)
        let new = keys.filter { !there.contains($0) }
        change { $0.albumPhotos[album, default: []] += new.map { .sample($0) } }
        return AlbumChange(count: UInt32(new.count), undo: new.isEmpty ? "" : "\(album) \(new.count)")
    }
    func removeFromAlbum(album: String, keys: [Int64]) throws -> AlbumChange {
        try fail()
        let before = now.albumPhotos[album, default: []].count
        change { $0.albumPhotos[album, default: []].removeAll { keys.contains($0.key) } }
        let count = before - now.albumPhotos[album, default: []].count
        return AlbumChange(count: UInt32(count), undo: "\(album) -\(count)")
    }
    func undoInAlbum(undo: String) throws {
        try fail()
        change { $0.undone.append(undo) }
    }
    func setAlbumCover(album: String, key: Int64?) throws {
        try fail()
        change { answers in
            for index in answers.albums.indices where answers.albums[index].id == album {
                answers.albums[index].cover = key
                answers.albums[index].isCoverChosen = key != nil
            }
        }
    }
    func withStacks(keys: [Int64], scope: PhotoScope) throws -> [Int64] { keys + now.stacked }

    func searchId(search: Search) throws -> String { String(describing: search) }
    func search(id: String, wanted: UInt32) throws -> SearchResults {
        change { $0.wanted.append(wanted) }
        try fail()
        return now.results
    }
    func unknownResults(id: String) throws -> UInt32 { now.unknown }
    func searchOffers() throws -> SearchOffers { now.offers }
    func people(library: LibraryPart) throws -> [Person] { now.people }
    func face(id: String) throws -> Picture { throw Problem.Failed(details: "no face") }
    func faceVersion(id: String) throws -> UInt32 { 0 }
    func facesOf(person: String) throws -> [String] {
        now.faces.values.joined().filter { $0.person == person }.map(\.id)
    }
    func facesIn(key: Int64) throws -> PhotoFaces {
        PhotoFaces(geometry: nil, takesFrames: true, faces: now.faces[key] ?? [])
    }
    func peopleStatus() throws -> PeopleStatus {
        try fail()
        return now.status
    }
    func peopleQuestions() throws -> PeopleQuestions {
        try fail()
        return now.questions
    }
    func renamePerson(person: String, name: String) throws -> String {
        try say("\(person) is \(name)") { people in
            guard let index = people.firstIndex(where: { $0.id == person }) else { return }
            people[index].name = name
        }
    }
    func setPersonHidden(person: String, isHidden: Bool) throws -> String {
        try say("\(person) is \(isHidden ? "hidden" : "shown")") { people in
            guard let index = people.firstIndex(where: { $0.id == person }) else { return }
            people[index].isHidden = isHidden
        }
    }
    func setPersonFace(person: String, face: String) throws { _ = try say("\(person) by \(face)") }
    func mergePeople(person: String, other: String) throws -> String {
        try say("\(other) is \(person)") { people in people.removeAll { $0.id == other } }
    }
    func keepPeopleApart(person: String, other: String) throws -> String { try say("\(person) is not \(other)") }
    func assignFaces(faces: Faces, to: Somebody) throws -> String { try say("\(faces) to \(to)") }
    func rejectFaces(faces: Faces, person: String) throws -> String { try say("\(faces) not \(person)") }
    func addFace(key: Int64, frame: Frame, geometry: String?, of: Somebody) throws -> String { try say("\(frame) in \(key) to \(of)") }
    func moveFace(face: String, frame: Frame, geometry: String?) throws -> String { try say("\(face) at \(frame)") }
    func dismissFace(face: String) throws -> String { try say("\(face) is none") }
    func undoAboutPeople(undo: String) throws {
        try fail()
        change { $0.undone.append(undo) }
    }

    func editStatus(key: Int64) throws -> EditStatus { now.edits[key] ?? .none }
    func resetEdits(keys: [Int64]) throws -> Edited {
        try fail()
        let edited = keys.filter { now.edits[$0] != nil }
        change { answers in for key in edited { answers.edits[key] = nil } }
        return Edited(count: UInt32(edited.count), undo: edited.isEmpty ? "" : "edits of \(edited)")
    }
    func undoEdits(undo: String) throws {
        try fail()
        change { $0.undone.append(undo) }
    }

    func openEditor(key: Int64) throws -> Opening {
        try fail()
        if now.makings > 0 {
            change { $0.makings -= 1 }
            return .making
        }
        guard let opening = now.openings[key] else { throw Problem.Unreachable }
        return opening
    }
    func lookOffers() throws -> LookOffers { now.looks }
    func refreshPresets() {}

    private func say(_ said: String, _ act: (inout [Person]) -> Void = { _ in }) throws -> String {
        try fail()
        change {
            $0.said.append(said)
            act(&$0.people)
        }
        return said
    }

    func places(library: LibraryPart) throws -> [SearchPlace] { [] }
    func keywords() throws -> [String] { [] }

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

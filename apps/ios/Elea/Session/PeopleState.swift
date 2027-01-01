import EleaEngine
import Foundation
import Observation

/// The people in the photos of who is signed in, once a page asked for them.
@Observable
final class PeopleState {
    /// With the hidden ones.
    fileprivate(set) var all: [Person]?
    /// What the server says about its recognition; nil until it answered.
    fileprivate(set) var status: PeopleStatus?
    /// What was said here not to be so.
    private(set) var denied: Set<Denial> = []
    /// Who became somebody else here, by their ids, until the library has them as themselves again.
    fileprivate private(set) var merged: [String: String] = [:]

    subscript(id: String) -> Person? { all?.first { $0.id == id } }

    /// Who the person with this id became here, or still is.
    func now(_ id: String) -> String {
        var id = id
        while let other = merged[id] { id = other }
        return id
    }

    func merged(_ id: String, into other: String) {
        // Whoever that one once became, they are themselves again.
        merged[other] = nil
        merged[id] = other
    }

    func parted(_ id: String) { merged[id] = nil }

    /// Takes what was read while these had become one already. Who is there nevertheless is themselves again: the server
    /// refused it, or somebody took it back elsewhere.
    fileprivate func take(_ all: [Person], knowing merged: [String: String]) {
        for person in all where merged[person.id] != nil && merged[person.id] == self.merged[person.id] { parted(person.id) }
        if all != self.all { self.all = all }
    }

    func deny(_ guess: Guess) { denied.insert(Denial(face: guess.face, person: guess.person)) }
    func allow(_ guess: Guess) { denied.remove(Denial(face: guess.face, person: guess.person)) }
}

/// The photos that show a person, kept up to date for as long as somebody holds on to them.
@Observable
final class OpenPerson: PhotoSet {
    let id: String
    private(set) var timeline: Timeline?
    var scope: PhotoScope { .person(id: id) }

    @ObservationIgnored private let engine: any EngineProtocol
    @ObservationIgnored private lazy var rereading = Rereading { [weak self] in await self?.read() }

    fileprivate init(id: String, engine: any EngineProtocol) {
        self.id = id
        self.engine = engine
    }

    func reread() async { await rereading.again() }

    private func read() async {
        let (engine, scope) = (engine, scope)
        // What was shown before stays where the store does not answer.
        guard let timeline = try? await blocking({ Timeline(try engine.photos(scope: scope)) }) else { return }
        if timeline != self.timeline { self.timeline = timeline }
    }
}

/// The people as the session keeps them.
final class People {
    let state = PeopleState()
    private var isWanted = false
    private var open: [Weak<OpenPerson>] = []
    private var faces: [Weak<OpenFaces>] = []
    private let engine: () -> (any EngineProtocol)?
    private lazy var rereading = Rereading { [weak self] in await self?.read() }

    init(engine: @escaping () -> (any EngineProtocol)?) { self.engine = engine }

    /// Reads them now, and from now on whenever they may have changed.
    func want() async {
        isWanted = true
        await rereading.again()
    }

    func reread() async {
        open.removeAll { $0.value == nil }
        faces.removeAll { $0.value == nil }
        for person in open { Task { await person.value?.reread() } }
        for faces in faces { Task { await faces.value?.reread() } }
        if isWanted { await rereading.again() }
    }

    func open(_ id: String) throws(Problem) -> OpenPerson {
        guard let engine = engine() else { throw .Failed(details: "the library is not open") }
        let person = OpenPerson(id: id, engine: engine)
        open.append(Weak(value: person))
        Task { await person.reread() }
        return person
    }

    /// The faces in the photo with this key, the same for all who show them at a time.
    func faces(in key: Int64) throws(Problem) -> OpenFaces {
        if let open = faces.lazy.compactMap(\.value).first(where: { $0.key == key }) { return open }
        guard let engine = engine() else { throw .Failed(details: "the library is not open") }
        let open = OpenFaces(key: key, state: state, engine: engine)
        faces.append(Weak(value: open))
        Task { await open.reread() }
        return open
    }

    /// Asks the server whether it looks for faces and how many questions it has.
    func ask() async {
        // The people are here without it, and the page says when it is out of reach.
        guard let engine = engine(), let status = try? await blocking({ try engine.peopleStatus() }) else { return }
        if status != state.status { state.status = status }
    }

    /// Whoever signs in next may have another server.
    func forget() { state.status = nil }

    private func read() async {
        let merged = state.merged
        guard let engine = engine(), let all = try? await blocking({ try engine.people(library: .all) }) else { return }
        state.take(all, knowing: merged)
    }
}

struct Weak<Value: AnyObject> {
    weak var value: Value?
}

/// The people as their page lists them, each group in the order the library has them in.
struct PeopleGroups: Equatable {
    let named: [Person]
    let unnamed: [Person]
    let hidden: [Person]

    init(_ people: [Person]) {
        named = people.filter { !$0.isHidden && !$0.name.isEmpty }
        unnamed = people.filter { !$0.isHidden && $0.name.isEmpty }
        hidden = people.filter(\.isHidden)
    }
}

extension Person {
    /// What to call them, also while nobody named them.
    var label: String { name.isEmpty ? String(localized: .personUnnamed) : name }
}

extension AlikePeople {
    /// Who stays when they become one comes first: the one with a name, else the one in more photos.
    var keptFirst: (kept: Person, other: Person) {
        let isOtherBetter = one.name.isEmpty == other.name.isEmpty ? other.count > one.count : one.name.isEmpty
        return isOtherBetter ? (other, one) : (one, other)
    }
}

extension String {
    /// Whether a reader takes both for the same name.
    func isSameName(as other: String) -> Bool {
        let (one, other) = (trimmingCharacters(in: .whitespacesAndNewlines), other.trimmingCharacters(in: .whitespacesAndNewlines))
        return one.compare(other, options: [.caseInsensitive, .diacriticInsensitive]) == .orderedSame
    }
}

import EleaEngine
import Foundation
import Observation

/// A face in a photo with what only the server knows of it, less what was denied here.
struct PhotoFace: Equatable, Identifiable {
    let face: Face
    /// Who it may be while nobody said so.
    let guess: Guess?
    /// A user drew the frame around it.
    let isDrawn: Bool

    var id: String { face.id }
    var isNamed: Bool { !face.name.isEmpty }
}

/// A guess of the server that is wrong. What it says next may be older.
struct Denial: Hashable {
    let face: String
    let person: String
}

/// The faces in a photo, kept up to date for as long as somebody holds on to them.
@Observable
final class OpenFaces {
    /// Nil until they were read for the first time.
    private(set) var found: PhotoFaces?
    private var guesses: [Guess] = []
    /// Whose frames somebody drew. A sync does not say so, but what was once drawn stays that.
    private var drawn: Set<String> = []

    @ObservationIgnored let key: Int64
    @ObservationIgnored private var isAsked = false
    @ObservationIgnored private let state: PeopleState
    @ObservationIgnored private let engine: any EngineProtocol
    @ObservationIgnored private lazy var rereading = Rereading { [weak self] in await self?.read() }

    init(key: Int64, state: PeopleState, engine: any EngineProtocol) {
        self.key = key
        self.state = state
        self.engine = engine
    }

    /// From left to right.
    var all: [PhotoFace] {
        let denied = state.denied
        return (found?.faces ?? []).map { face in
            let guess = face.name.isEmpty ? guesses.first { $0.face == face.id } : nil
            return PhotoFace(
                face: face,
                guess: guess.flatMap { denied.contains(Denial(face: face.id, person: $0.person)) ? nil : $0 },
                isDrawn: drawn.contains(face.id)
            )
        }
    }

    /// Asks the server who those without a name may be, unless it was asked already.
    func ask() async {
        guard !isAsked else { return }
        isAsked = true
        let (engine, key) = (engine, key)
        // Without an answer they are only without guesses.
        if let details = try? await blocking({ try engine.details(key: key, album: nil) }) { take(details) } else { isAsked = false }
    }

    func take(_ details: PhotoDetails) {
        isAsked = true
        guesses = details.guesses
        drawn.formUnion(details.drawnFaces)
    }

    func reread() async { await rereading.again() }

    private func read() async {
        let (engine, key) = (engine, key)
        guard let found = try? await blocking({ try engine.facesIn(key: key) }) else { return }
        guard found != self.found else { return }
        drawn.formUnion(found.faces.filter(\.isDrawn).map(\.id))
        let known = Set((self.found ?? found).faces.map(\.id))
        self.found = found
        // The server was asked before it had these.
        if isAsked, !known.isSuperset(of: found.faces.map(\.id)) {
            isAsked = false
            await ask()
        }
    }
}

/// The faces of a photo in the order a list has them.
struct SortedFaces: Equatable {
    /// Those with a name, or perhaps one.
    let known: [PhotoFace]
    let unknown: [PhotoFace]
    /// Whom an edit cut away. They are in the photo all the same; nobody can say any more who the others were.
    let away: [PhotoFace]

    init(_ faces: [PhotoFace]) {
        let seen = faces.filter { $0.face.frame != nil }
        known = seen.filter { $0.isNamed || $0.guess != nil }
        unknown = seen.filter { !$0.isNamed && $0.guess == nil }
        away = faces.filter { $0.face.frame == nil && $0.isNamed }
    }

    var isEmpty: Bool { known.isEmpty && unknown.isEmpty && away.isEmpty }
}

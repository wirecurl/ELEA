import EleaEngine
import Foundation

/// What is said about people shows at once, reaches the server when it can, and is told with a way to take it back.
extension Session {
    /// An empty name takes the one they have away.
    func rename(_ person: Person, to name: String) async throws(Problem) {
        try await say(String(localized: name.isEmpty ? .personNameRemoved : .personNamed(name))) {
            try $0.renamePerson(person: person.id, name: name)
        }
    }

    func setHidden(_ person: Person, _ isHidden: Bool) async throws(Problem) {
        try await say(String(localized: isHidden ? .personHidden : .personShown)) {
            try $0.setPersonHidden(person: person.id, isHidden: isHidden)
        }
    }

    /// Shows a person by one of their faces.
    func setFace(of person: String, to face: String) async throws(Problem) {
        let engine = try opened
        try await blocking { try engine.setPersonFace(person: person, face: face) }
        notices.tell(String(localized: .personCoverSet))
    }

    /// Makes `other` one with a person, who stays.
    func merge(_ other: Person, into person: Person) async throws(Problem) {
        let people = people.state
        let isDone = try await say(String(localized: .personMerged(person.label))) {
            try $0.mergePeople(person: person.id, other: other.id)
        } onUndo: {
            people.parted(other.id)
        }
        if isDone { people.merged(other.id, into: person.id) }
    }

    func keepApart(_ one: Person, _ other: Person) async throws(Problem) {
        try await say(String(localized: .peopleKeptApart)) { try $0.keepPeopleApart(person: one.id, other: other.id) }
    }

    /// Says whose faces these are, and tells `done`.
    func assign(_ faces: Faces, to somebody: Somebody, done: String) async throws(Problem) {
        try await say(done) { try $0.assignFaces(faces: faces, to: somebody) }
    }

    /// Says that these faces are not those of the person with this id, and tells `done`.
    func reject(_ faces: Faces, of person: String, done: String) async throws(Problem) {
        try await say(done) { try $0.rejectFaces(faces: faces, person: person) }
    }

    /// What the server is not sure about, for which it has to be asked.
    func peopleQuestions() async throws(Problem) -> PeopleQuestions {
        let engine = try opened
        return try await blocking { try engine.peopleQuestions() }
    }

    /// The faces of a person, the largest in their photo first.
    func faces(of person: String) async throws(Problem) -> [String] {
        let engine = try opened
        return try await blocking { try engine.facesOf(person: person) }
    }

    /// The faces of the person with this id in one photo alone, without those in the rest of its stack.
    func faces(of person: String, in key: Int64) async throws(Problem) -> Faces {
        let engine = try opened
        let faces = try await blocking { try engine.facesIn(key: key) }.faces
        return .these(ids: faces.filter { $0.person == person }.map(\.id))
    }

    /// Returns whether it changed anything.
    @discardableResult
    private func say(
        _ done: String,
        _ change: @escaping @Sendable (any EngineProtocol) throws -> String,
        onUndo: @escaping () -> Void = {}
    ) async throws(Problem) -> Bool {
        let engine = try opened
        let undo = try await blocking { try change(engine) }
        guard !undo.isEmpty else { return false }
        notices.tell(done) { [weak self] in
            guard let self else { return }
            do throws(Problem) {
                let engine = try opened
                try await blocking { try engine.undoAboutPeople(undo: undo) }
                onUndo()
            } catch {
                notices.tell(error.message)
            }
        }
        return true
    }
}

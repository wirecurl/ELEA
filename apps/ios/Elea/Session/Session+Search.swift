import EleaEngine
import Foundation

/// What a search can be narrowed to.
extension Session {
    /// Those with a name in this part of the library, by that.
    func namedPeople(in library: LibraryPart) async throws(Problem) -> [Person] {
        let engine = try opened
        let people = try await blocking { try engine.people(library: library) }
        return people.filter { !$0.name.isEmpty }.sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }

    /// Where photos of this part of the library were taken, the place with the most first.
    func places(in library: LibraryPart) async throws(Problem) -> [SearchPlace] {
        let engine = try opened
        return try await blocking { try engine.places(library: library) }
    }

    /// The keywords of the photos, the most common first.
    func keywords() async throws(Problem) -> [String] {
        let engine = try opened
        return try await blocking { try engine.keywords() }
    }

    /// The picture of a face; nil for one that cannot be had.
    func face(_ id: String) async -> LoadedPicture? {
        guard let engine = try? opened else { return nil }
        return try? await blocking { LoadedPicture(try engine.face(id: id)) }
    }
}

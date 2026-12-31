import EleaEngine
import Foundation
import Observation

/// What a person is asked before something happens to an album, and what came of it.
@Observable
final class AlbumDealings {
    enum Question: Equatable {
        case create
        case rename(Album)
        case delete(Album)
        case leave(Album)
    }

    private(set) var question: Question?
    /// As it is being typed for a new or renamed album.
    var name = ""
    /// Why the last one was not done.
    var problem: Problem?

    @ObservationIgnored private let session: Session

    init(session: Session) { self.session = session }

    var isNamed: Bool { !trimmed.isEmpty }

    private var trimmed: String { name.trimmingCharacters(in: .whitespacesAndNewlines) }

    func ask(_ question: Question) {
        name = if case .rename(let album) = question { album.name } else { "" }
        problem = nil
        self.question = question
    }

    func dismiss() { question = nil }

    /// Makes the album that was named and returns its id.
    func create() async -> String? {
        let name = trimmed
        question = nil
        guard !name.isEmpty else { return nil }
        do throws(Problem) { return try await session.createAlbum(name) } catch { problem = error }
        return nil
    }

    func rename(_ album: Album) async {
        let name = trimmed
        question = nil
        guard !name.isEmpty, name != album.name else { return }
        do throws(Problem) { try await session.renameAlbum(album.id, to: name) } catch { problem = error }
    }

    /// Deletes an album of the user's, or leaves one of somebody else. Returns whether it is gone.
    func end(_ album: Album) async -> Bool {
        question = nil
        do throws(Problem) {
            if album.role == .owner {
                try await session.deleteAlbum(album.id)
            } else {
                try await session.leaveAlbum(album.id)
            }
            return true
        } catch {
            problem = error
            return false
        }
    }
}

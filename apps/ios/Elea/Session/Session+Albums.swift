import EleaEngine
import Foundation

/// Each shows at once and reaches the server when it can, unless it says otherwise.
extension Session {
    /// Makes an album and returns its id.
    func createAlbum(_ name: String) async throws(Problem) -> String {
        let engine = try opened
        let id = try await blocking { try engine.createAlbum(name: name) }
        // Whoever opens it next finds it.
        await albums.want()
        return id
    }

    func renameAlbum(_ id: String, to name: String) async throws(Problem) {
        let engine = try opened
        try await blocking { try engine.renameAlbum(album: id, name: name) }
    }

    /// Deletes an album for everyone who sees it. What is in it stays in the library.
    func deleteAlbum(_ id: String) async throws(Problem) {
        let engine = try opened
        try await blocking { try engine.deleteAlbum(album: id) }
    }

    /// Leaves an album of somebody else, for which it needs the server.
    func leaveAlbum(_ id: String) async throws(Problem) {
        let engine = try opened
        try await blocking { try engine.leaveAlbum(album: id) }
    }

    /// Adds photos to these albums and tells of it.
    func add(_ keys: [Int64], to albums: [Album]) async throws(Problem) {
        let engine = try opened
        let ids = albums.map(\.id)
        let changes = try await blocking { try ids.map { try engine.addToAlbum(album: $0, keys: keys) } }.filter { $0.count > 0 }
        if changes.isEmpty {
            notices.tell(String(localized: .albumThereAlready))
        } else {
            let told = albums.count == 1 ? LocalizedStringResource.albumAdded(albums[0].name) : .albumAddedSeveral(albums.count)
            notices.tell(String(localized: told), undo: undoing(changes))
        }
    }

    /// Takes photos out of an album and tells of it.
    func remove(_ keys: [Int64], from album: String) async throws(Problem) {
        let engine = try opened
        let change = try await blocking { try engine.removeFromAlbum(album: album, keys: keys) }
        if change.count > 0 { notices.tell(String(localized: .albumRemoved(Int(change.count))), undo: undoing([change])) }
    }

    /// Has an album shown by the photo of `key`, or without one by the photo the server picks.
    func setCover(of album: String, to key: Int64?) async throws(Problem) {
        let engine = try opened
        try await blocking { try engine.setAlbumCover(album: album, key: key) }
        notices.tell(String(localized: key == nil ? .albumCoverReset : .albumCoverChosen))
    }

    private func undoing(_ changes: [AlbumChange]) -> () async -> Void {
        { [weak self] in
            guard let self else { return }
            do throws(Problem) {
                let engine = try opened
                // The last one first, as they built on each other.
                try await blocking { for change in changes.reversed() { try engine.undoInAlbum(undo: change.undo) } }
            } catch {
                notices.tell(error.message)
            }
        }
    }
}

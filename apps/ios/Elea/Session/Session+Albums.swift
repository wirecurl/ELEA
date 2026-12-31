import EleaEngine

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
}

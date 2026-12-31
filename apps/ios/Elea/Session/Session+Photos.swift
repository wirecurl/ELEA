import EleaEngine
import UIKit

extension Session {
    /// Where the pictures of the library come from, for as long as it is open.
    var pictures: any PictureSource {
        get throws(Problem) { EnginePictures(engine: try opened) }
    }

    /// What is known of a photo, and in the `album` it is shown in of how it came there.
    func details(of key: Int64, in album: String?) async throws(Problem) -> PhotoDetails {
        let engine = try opened
        return try await blocking { try engine.details(key: key, album: album) }
    }

    /// Where a player finds the video of a photo, or with `motion` that of a Live Photo, which may have none.
    func videoAddress(of key: Int64, motion: Bool) async throws(Problem) -> URL? {
        let engine = try opened
        let address = try await blocking { motion ? try engine.motionAddress(key: key) : try engine.videoAddress(key: key) }
        return address.flatMap(URL.init(string:))
    }

    func setFavorite(_ keys: [Int64], _ isFavorite: Bool) async throws(Problem) {
        let engine = try opened
        try await blocking { try engine.setFavorite(keys: keys, isFavorite: isFavorite) }
    }

    /// Moves photos to the trash, from where they can be brought back.
    func trash(_ keys: [Int64]) async throws(Problem) {
        let engine = try opened
        try await blocking { try engine.trash(keys: keys) }
    }

    /// The same, with all that their stacks have in `album` or else in the timeline.
    func trash(_ keys: [Int64], stacksIn album: String?) async throws(Problem) {
        let engine = try opened
        try await blocking { try engine.trash(keys: try engine.withStacks(keys: keys, album: album)) }
    }
}

private nonisolated struct EnginePictures: PictureSource {
    let engine: any EngineProtocol

    func kept(_ key: Int64, _ size: PictureSize) async -> LoadedPicture? {
        try? await blocking { try engine.keptPicture(key: key, size: size).flatMap(LoadedPicture.init) }
    }

    func fetched(_ key: Int64, _ size: PictureSize) async -> LoadedPicture? {
        // The page says when the server is out of reach; a photo keeps its colour.
        try? await blocking { LoadedPicture(try engine.picture(key: key, size: size)) }
    }
}

import EleaEngine
import UIKit

extension Session {
    /// Where the pictures of the library come from, for as long as it is open.
    var pictures: any PictureSource {
        get throws(Problem) { EnginePictures(engine: try opened) }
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

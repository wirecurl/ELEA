import EleaEngine

nonisolated extension Photo {
    static func sample(
        _ key: Int64,
        taken: Int64 = 1_798_137_000,
        ratio: Float = 1.5,
        version: UInt32 = 1,
        isVideo: Bool = false,
        isLive: Bool = false,
        isFavorite: Bool = false,
        isAlbumOnly: Bool = false
    ) -> Photo {
        Photo(
            key: key,
            taken: taken,
            ratio: ratio,
            color: 0x336699,
            version: version,
            durationMs: isVideo ? 65_000 : 0,
            stack: 0,
            isVideo: isVideo,
            isLive: isLive,
            isFavorite: isFavorite,
            isShared: false,
            isAlbumOnly: isAlbumOnly,
            isRemovable: false
        )
    }
}

nonisolated extension Album {
    static func sample(_ id: String, name: String = "Lake", role: AlbumRole = .owner, count: UInt32 = 0) -> Album {
        Album(
            id: id,
            name: name,
            count: count,
            cover: nil,
            isCoverChosen: false,
            role: role,
            owner: role == .owner ? nil : "Ben",
            members: 0,
            isSmart: false,
            lacksCriteria: false,
            isRead: true
        )
    }
}

nonisolated extension Person {
    static func sample(
        _ id: String,
        name: String = "Ada",
        isHidden: Bool = false,
        isShared: Bool = false,
        count: UInt32 = 1
    ) -> Person {
        Person(id: id, name: name, isHidden: isHidden, isShared: isShared, count: count, face: nil)
    }
}

nonisolated extension Face {
    static func sample(
        _ id: String,
        person: String? = nil,
        name: String = "",
        frame: Frame? = Frame(left: 0.4, top: 0.2, width: 0.1, height: 0.2)
    ) -> Face {
        Face(id: id, person: person, name: name, frame: frame, isDrawn: false)
    }
}

nonisolated extension PhotoDetails {
    /// A photo nothing is known of but for its faces.
    static func sample(guesses: [Guess] = [], drawnFaces: [String] = []) -> PhotoDetails {
        PhotoDetails(
            fileName: nil,
            fileSize: nil,
            width: nil,
            height: nil,
            camera: nil,
            lens: nil,
            description: nil,
            place: nil,
            contributor: nil,
            addedToAlbumBy: nil,
            guesses: guesses,
            drawnFaces: drawnFaces
        )
    }
}

nonisolated extension SearchPlace {
    static let basel = SearchPlace(
        id: 7,
        place: PhotoPlace(city: "Basel", germanCity: nil, region: "Basel-City", germanRegion: "Basel-Stadt", country: "CH"),
        count: 3
    )
}

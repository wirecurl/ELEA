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
    static func sample(_ id: String, name: String = "Ada", isShared: Bool = false) -> Person {
        Person(id: id, name: name, isShared: isShared, count: 1, face: nil)
    }
}

nonisolated extension SearchPlace {
    static let basel = SearchPlace(
        id: 7,
        place: PhotoPlace(city: "Basel", germanCity: nil, region: "Basel-City", germanRegion: "Basel-Stadt", country: "CH"),
        count: 3
    )
}

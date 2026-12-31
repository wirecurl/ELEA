import EleaEngine

nonisolated extension Photo {
    static func sample(
        _ key: Int64,
        taken: Int64 = 1_798_137_000,
        ratio: Float = 1.5,
        version: UInt32 = 1,
        isVideo: Bool = false,
        isLive: Bool = false,
        isFavorite: Bool = false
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
            isShared: false
        )
    }
}

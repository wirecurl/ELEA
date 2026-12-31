import EleaEngine
import UIKit

/// Where pictures come from. Both answer nil for one that cannot be had.
nonisolated protocol PictureSource: Sendable {
    /// The best this device has.
    func kept(_ key: Int64, _ size: PictureSize) async -> LoadedPicture?
    func fetched(_ key: Int64, _ size: PictureSize) async -> LoadedPicture?
}

nonisolated struct LoadedPicture: Sendable {
    let image: UIImage
    let version: UInt32
    let standsIn: Bool

    func isCurrent(for version: UInt32) -> Bool { self.version == version && !standsIn }
}

/// Has the pictures of the photos on the screen in memory. What is no longer wanted before it arrived is dropped, and a
/// picture whose photo changed stays until the new one is there.
final class PictureLoader {
    private struct Entry {
        let picture: LoadedPicture
        let size: PictureSize
        var used: Int
        var bytes: Int { (picture.image.cgImage?.bytesPerRow ?? 0) * (picture.image.cgImage?.height ?? 0) }
    }

    private struct Wish: Hashable {
        let key: Int64
        let version: UInt32
        let size: PictureSize
    }

    /// Reading and decoding keep this many threads busy, which leaves some for the rest.
    private static let readers = 4
    /// On their own, so that a slow server does not hold up what this device has.
    private static let fetchers = 8

    /// Told of each photo that has another picture.
    var onArrival: (Int64) -> Void = { _ in }

    private let source: any PictureSource
    private let limit: Int
    private var entries: [Int64: Entry] = [:]
    private var bytes = 0
    private var uses = 0
    private var wishes: [Wish] = []
    private var wanted: Set<Int64> = []
    private var fetches = false
    private var reading: Set<Int64> = []
    private var fetching: Set<Int64> = []
    /// What this device does not have, or not in this version, and what the server did not give either.
    private var absent: Set<Wish> = []
    private var failed: Set<Wish> = []

    init(source: any PictureSource, limit: Int = PictureLoader.share) {
        self.source = source
        self.limit = limit
    }

    /// A share of the memory of the device.
    private nonisolated static let share = min(max(Int(ProcessInfo.processInfo.physicalMemory / 32), 64 << 20), 256 << 20)

    subscript(key: Int64) -> UIImage? {
        uses += 1
        entries[key]?.used = uses
        return entries[key]?.picture.image
    }

    /// The pictures of these photos, the most urgent first, in place of what was wanted before. Unless it `fetches`, the
    /// server is asked for none.
    func want(_ photos: some Sequence<Photo>, size: PictureSize, fetches: Bool) {
        wishes = photos.map { Wish(key: $0.key, version: $0.version, size: size) }
        wanted = Set(wishes.map(\.key))
        self.fetches = fetches
        proceed()
    }

    /// Asks the server again for what it did not give.
    func retry() {
        failed.removeAll()
        proceed()
    }

    private func proceed() {
        for wish in wishes {
            if reading.count >= Self.readers, !fetches || fetching.count >= Self.fetchers { return }
            guard !isFulfilled(wish), !reading.contains(wish.key), !fetching.contains(wish.key) else { continue }
            if !absent.contains(wish) {
                if reading.count < Self.readers { read(wish) }
            } else if fetches, !failed.contains(wish), fetching.count < Self.fetchers {
                fetch(wish)
            }
        }
    }

    private func isFulfilled(_ wish: Wish) -> Bool {
        guard let entry = entries[wish.key] else { return false }
        return entry.picture.isCurrent(for: wish.version) && entry.size.isEnough(for: wish.size)
    }

    private func read(_ wish: Wish) {
        reading.insert(wish.key)
        Task {
            let picture = await source.kept(wish.key, wish.size)
            reading.remove(wish.key)
            if let picture { keep(picture, for: wish) }
            if picture?.isCurrent(for: wish.version) != true { absent.insert(wish) }
            proceed()
        }
    }

    private func fetch(_ wish: Wish) {
        fetching.insert(wish.key)
        Task {
            let picture = await source.fetched(wish.key, wish.size)
            fetching.remove(wish.key)
            if let picture { keep(picture, for: wish) }
            if picture?.isCurrent(for: wish.version) != true { failed.insert(wish) }
            proceed()
        }
    }

    private func keep(_ picture: LoadedPicture, for wish: Wish) {
        // Scrolled past; to keep it would push out what is on the screen.
        guard wanted.contains(wish.key) else { return }
        uses += 1
        let entry = Entry(picture: picture, size: wish.size, used: uses)
        bytes += entry.bytes - (entries[wish.key]?.bytes ?? 0)
        entries[wish.key] = entry
        if bytes > limit { makeRoom() }
        onArrival(wish.key)
    }

    private func makeRoom() {
        for (key, entry) in entries.sorted(by: { $0.value.used < $1.value.used }) where !wanted.contains(key) {
            entries[key] = nil
            bytes -= entry.bytes
            // Some more than needed, or the next picture would ask for room again.
            if bytes < limit * 3 / 4 { return }
        }
    }
}

private nonisolated extension PictureSize {
    func isEnough(for size: PictureSize) -> Bool { rank >= size.rank }

    private var rank: Int {
        switch self {
        case .tiny: 0
        case .tile: 1
        case .screen: 2
        }
    }
}

nonisolated extension LoadedPicture {
    /// Ready to be drawn, so that the main thread has nothing left to do for it.
    init?(_ picture: Picture) {
        let (width, height) = (Int(picture.width), Int(picture.height))
        guard let space = CGColorSpace(name: CGColorSpace.sRGB), let provider = CGDataProvider(data: picture.pixels as CFData),
            let image = CGImage(
                width: width,
                height: height,
                bitsPerComponent: 8,
                bitsPerPixel: 32,
                bytesPerRow: width * 4,
                space: space,
                bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.noneSkipLast.rawValue),
                provider: provider,
                decode: nil,
                shouldInterpolate: true,
                intent: .defaultIntent
            )
        else { return nil }
        let whole = UIImage(cgImage: image)
        self.init(image: whole.preparingForDisplay() ?? whole, version: picture.version, standsIn: picture.standsIn)
    }
}

import EleaEngine
import Observation

/// The photos a person picks in a grid to do something with all of them.
@Observable
final class Selection {
    private(set) var isActive = false
    var keys: Set<Int64> = []

    /// Has the grid pick photos.
    func begin() { isActive = true }

    func end() {
        isActive = false
        keys = []
    }

    /// Lets go of photos that are no longer there.
    func keep(in timeline: Timeline) {
        let left = keys.filter { timeline.index(of: $0) != nil }
        if left.count != keys.count { keys = left }
    }
}

/// What the picked photos are together, which decides what can be done with them.
struct Picked: Equatable {
    /// In the order they are shown in.
    let keys: [Int64]
    /// With those of their stacks.
    let count: Int
    let areFavorites: Bool
    let areRemovable: Bool
    let hasShared: Bool
    /// Some are in none of the user's libraries.
    let hasAlbumOnly: Bool

    init(_ keys: Set<Int64>, in timeline: Timeline) {
        let photos = keys.compactMap(timeline.index).sorted().map { timeline.photos[$0] }
        self.keys = photos.map(\.key)
        count = photos.reduce(0) { $0 + max(1, Int($1.stack)) }
        areFavorites = photos.allSatisfy(\.isFavorite)
        areRemovable = photos.allSatisfy(\.isRemovable)
        hasShared = photos.contains(where: \.isShared)
        hasAlbumOnly = photos.contains(where: \.isAlbumOnly)
    }

    var isEmpty: Bool { keys.isEmpty }
}

/// What a finger picks on its way over the photos, or lets go of where it began on a picked one.
struct Sweep {
    let start: Int64
    /// What was picked when it began.
    let before: Set<Int64>

    /// What is picked with the finger over `key`: going back takes back what it did.
    func picked(to key: Int64, in timeline: Timeline) -> Set<Int64>? {
        guard let from = timeline.index(of: start), let to = timeline.index(of: key) else { return nil }
        let passed = timeline.photos[min(from, to)...max(from, to)].map(\.key)
        return before.contains(start) ? before.subtracting(passed) : before.union(passed)
    }
}

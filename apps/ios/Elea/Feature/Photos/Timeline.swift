import EleaEngine
import Foundation

/// Photos and videos in the order they are shown in, and the months they are from.
nonisolated struct Timeline: Equatable, Sendable {
    struct Month: Equatable, Sendable {
        /// Its first moment by the clock where the photos were taken, read as UTC.
        let start: Date
        let photos: Range<Int>
    }

    let photos: [Photo]
    /// Without `hasMonths` only the one that all of them stand in.
    let months: [Month]
    /// Whether they are in the order they were taken in, so that months part them.
    let hasMonths: Bool
    private let places: [Int64: Int]

    init(_ photos: [Photo] = [], hasMonths: Bool = true) {
        self.photos = photos
        self.hasMonths = hasMonths
        months =
            if hasMonths {
                Self.months(of: photos)
            } else {
                photos.first.map { [Month(start: Date(clock: $0.taken), photos: photos.indices)] } ?? []
            }
        places = Dictionary(photos.enumerated().map { ($1.key, $0) }) { first, _ in first }
    }

    var isEmpty: Bool { photos.isEmpty }

    /// Where the photo with this key is; nil once it is gone.
    func index(of key: Int64) -> Int? { places[key] }

    /// The month of the photo at `index`.
    func month(at index: Int) -> Int { months.firstIndex(from: 0) { $0.photos.upperBound > index } }

    /// Whether every photo is where it is in `other`, in the same shape.
    func hasPlaces(of other: Timeline) -> Bool {
        hasMonths == other.hasMonths && photos.count == other.photos.count
            && zip(photos, other.photos).allSatisfy { $0.key == $1.key && $0.ratio == $1.ratio && $0.taken == $1.taken }
    }

    static func == (one: Timeline, other: Timeline) -> Bool {
        one.hasMonths == other.hasMonths && one.photos == other.photos
    }

    private static func months(of photos: [Photo]) -> [Month] {
        var months: [Month] = []
        var first = 0
        // Asked once a month: a calendar takes longer than all else here together.
        var current: DateInterval?
        for (index, photo) in photos.enumerated() {
            let taken = Date(clock: photo.taken)
            if let current, current.start <= taken, taken < current.end { continue }
            if let current { months.append(Month(start: current.start, photos: first..<index)) }
            current = Calendar.clock.dateInterval(of: .month, for: taken)
            first = index
        }
        if let current { months.append(Month(start: current.start, photos: first..<photos.count)) }
        return months
    }
}

nonisolated extension Date {
    /// What a clock showed, as seconds since 1970 read as UTC.
    init(clock seconds: Int64) { self.init(timeIntervalSince1970: TimeInterval(seconds)) }
}

nonisolated extension Calendar {
    /// For what a clock showed somewhere, which no time zone may move.
    static let clock: Calendar = {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = .gmt
        return calendar
    }()
}

nonisolated extension RandomAccessCollection where Index == Int {
    /// The first index from `start` on for which `isReached` holds, given that it then holds for all that follow; the end
    /// without any.
    func firstIndex(from start: Int, isReached: (Element) -> Bool) -> Int {
        var low = start
        var high = endIndex
        while low < high {
            let middle = low + (high - low) / 2
            if isReached(self[middle]) { high = middle } else { low = middle + 1 }
        }
        return low
    }
}

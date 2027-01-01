import EleaEngine
import Foundation

/// What a search is narrowed to, with the names of what was chosen.
nonisolated struct SearchFilters: Equatable {
    static let mostPeople = 10
    static let mostKeywords = 10

    var library = LibraryPart.all
    var isArchived = false
    var isFavorite = false
    var kind: MediaKind?
    var place: SearchPlace?
    /// All of them are to be seen.
    var people: [Person] = []
    /// The first and the last day, as a clock showed it.
    var from: Date?
    var to: Date?
    var collection: PhotoCollection?
    var labels = LabelFilter()

    var isSet: Bool { self != SearchFilters() }

    /// Each filter that can be set by itself.
    enum Part: Hashable {
        case photos, videos, collection, favorites, archived, people, place, dates, library(LibraryPart), stars, keywords
    }

    /// The first part that is set here to something else than before.
    func chosen(since before: SearchFilters) -> Part? {
        if let kind, kind != before.kind { return kind == .photo ? .photos : .videos }
        if collection != nil, collection != before.collection { return .collection }
        if isFavorite, !before.isFavorite { return .favorites }
        if isArchived, !before.isArchived { return .archived }
        if !people.isEmpty, people != before.people { return .people }
        if place != nil, place != before.place { return .place }
        if from != nil || to != nil, (from, to) != (before.from, before.to) { return .dates }
        if library != .all, library != before.library { return .library(library) }
        if labels.stars != nil || labels.isUnrated, (labels.stars, labels.isUnrated) != (before.labels.stars, before.labels.isUnrated) {
            return .stars
        }
        let isOtherMatch = labels.isAnyKeyword != before.labels.isAnyKeyword
        return !labels.keywords.isEmpty && (labels.keywords != before.labels.keywords || isOtherMatch) ? .keywords : nil
    }

    /// Places and people differ between the libraries, so those chosen in one say nothing in another.
    func within(_ library: LibraryPart) -> SearchFilters {
        var filters = self
        filters.library = library
        filters.place = nil
        filters.people = []
        return filters
    }

    /// As it is searched by: how many of the keywords have to match says nothing of fewer than two.
    var settled: SearchFilters {
        var filters = self
        if labels.keywords.count < 2 { filters.labels.isAnyKeyword = false }
        return filters
    }

    func search(for text: String) -> Search {
        Search(
            text: text,
            library: library,
            isArchived: isArchived,
            isFavorite: isFavorite,
            kind: kind,
            place: place?.id,
            people: people.map(\.id),
            from: from.map(\.clockDay),
            to: to.map(\.clockDay),
            collection: collection,
            stars: labels.stars,
            isUnrated: labels.isUnrated,
            keywords: labels.keywords,
            isAnyKeyword: labels.isAnyKeyword
        )
    }
}

/// What photos were given by somebody.
nonisolated struct LabelFilter: Equatable {
    /// At least so many.
    var stars: UInt8?
    var isUnrated = false
    var keywords: [String] = []
    /// One of the keywords is enough.
    var isAnyKeyword = false
}

private nonisolated extension Date {
    /// The days since 1970 to the one a clock showed.
    var clockDay: Int32 { Int32((timeIntervalSince1970 / 86_400).rounded(.down)) }
}

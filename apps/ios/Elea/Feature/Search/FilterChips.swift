import EleaEngine
import SwiftUI

/// The filters of a search in a row to swipe through; a tap on one that is set takes it back or asks anew.
struct FilterChips: View {
    /// What a filter asks for on a page of its own.
    enum Question {
        case people, place, dates, labels
    }

    let filters: SearchFilters
    let offers: SearchOffers?
    let onChange: (SearchFilters) -> Void
    let onAsk: (Question) -> Void

    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        ScrollViewReader { row in
            chips.onChange(of: filters) { before, filters in
                // Only as far as it takes to see all of what was chosen.
                guard let chosen = filters.chosen(since: before) else { return }
                withAnimation(reduceMotion ? nil : .smooth(duration: 0.25)) { row.scrollTo(chosen) }
            }
        }
    }

    private var chips: some View {
        ScrollView(.horizontal) {
            HStack(spacing: 8) {
                toggle(.lucideImages, .searchKindPhoto, \.kind, .photo).id(SearchFilters.Part.photos)
                toggle(.lucideVideo, .searchKindVideo, \.kind, .video).id(SearchFilters.Part.videos)
                // A server that does not know them would refuse the search.
                if offers?.hasCollections == true || filters.collection != nil { collections.id(SearchFilters.Part.collection) }
                toggle(.lucideHeart, .searchFavorites, \.isFavorite).id(SearchFilters.Part.favorites)
                toggle(.lucideArchive, .searchArchived, \.isArchived).id(SearchFilters.Part.archived)
                question(.people, .lucideUserRound, .searchPeople, people).id(SearchFilters.Part.people)
                question(.place, .lucideMapPin, .searchPlace, place).id(SearchFilters.Part.place)
                question(.dates, .lucideCalendar, .searchDates, filters.days.map { Text(verbatim: $0) }).id(SearchFilters.Part.dates)
                if offers?.hasSharedLibrary == true {
                    library(.lucideUserRound, .searchPersonal, .personal)
                    library(.lucideUsers, .searchShared, .shared)
                }
                labels
                if filters.isSet {
                    IconAction(icon: .lucideX, name: .searchClearFilters) { onChange(SearchFilters()) }
                }
            }
        }
        .contentMargins(.horizontal, Metrics.pageMargin, for: .scrollContent)
        .scrollIndicators(.hidden)
    }

    private func toggle(_ icon: ImageResource, _ name: LocalizedStringResource, _ filter: WritableKeyPath<SearchFilters, Bool>) -> some View
    {
        Chip(icon: icon, text: Text(name), isSet: filters[keyPath: filter]) { change { $0[keyPath: filter].toggle() } }
    }

    /// One of several values of which one at most is set.
    private func toggle<Value: Equatable>(
        _ icon: ImageResource,
        _ name: LocalizedStringResource,
        _ filter: WritableKeyPath<SearchFilters, Value?>,
        _ value: Value
    ) -> some View {
        let isSet = filters[keyPath: filter] == value
        return Chip(icon: icon, text: Text(name), isSet: isSet) { change { $0[keyPath: filter] = isSet ? nil : value } }
    }

    private func library(_ icon: ImageResource, _ name: LocalizedStringResource, _ part: LibraryPart) -> some View {
        let isSet = filters.library == part
        return Chip(icon: icon, text: Text(name), isSet: isSet) { onChange(filters.within(isSet ? .all : part)) }
            .id(SearchFilters.Part.library(part))
    }

    /// What is asked for on a page, and what was chosen there.
    private func question(_ question: Question, _ icon: ImageResource, _ name: LocalizedStringResource, _ chosen: Text?) -> some View {
        Chip(icon: icon, text: chosen ?? Text(name), isSet: chosen != nil) { onAsk(question) }
            .accessibilityLabel(Text(name))
            .accessibilityValue(chosen ?? Text(verbatim: ""))
    }

    private var collections: some View {
        Menu {
            Picker(selection: Binding(get: { filters.collection }, set: { chosen in change { $0.collection = chosen } })) {
                Text(.searchCollectionAny).tag(PhotoCollection?.none)
                ForEach(PhotoCollection.offered(withContents: offers?.hasContents == true, chosen: filters.collection), id: \.self) {
                    Text($0.name).tag(Optional($0))
                }
            } label: {
                Text(.searchCollection)
            }
            .pickerStyle(.inline)
            .labelsHidden()
        } label: {
            ChipLabel(
                icon: .lucideGalleryVerticalEnd,
                text: Text(filters.collection?.name ?? .searchCollection),
                isSet: filters.collection != nil
            )
        }
        .buttonStyle(.plain)
        .accessibilityLabel(Text(.searchCollection))
        .accessibilityValue(filters.collection.map { Text($0.name) } ?? Text(verbatim: ""))
    }

    private var people: Text? { filters.people.isEmpty ? nil : Text(filters.people.map(\.name), format: .list(type: .and)) }

    private var place: Text? { filters.place.map { Text(verbatim: $0.place.name()) } }

    @ViewBuilder
    private var labels: some View {
        let asked = filters.labels
        if let text = asked.starsText {
            Chip(icon: .lucideStar, text: Text(text), isSet: true) { change { ($0.labels.stars, $0.labels.isUnrated) = (nil, false) } }
                .id(SearchFilters.Part.stars)
        }
        if !asked.keywords.isEmpty {
            // With an "and" or an "or", which says which of the two it is.
            let text = Text(asked.keywords, format: .list(type: asked.isAnyKeyword ? .or : .and))
            Chip(icon: .lucideTags, text: text, isSet: true) { change { $0.labels.keywords = [] } }
                .id(SearchFilters.Part.keywords)
        }
        if offers?.hasLabels == true {
            IconAction(icon: .lucideListFilterPlus, name: .searchMoreFilters) { onAsk(.labels) }
        }
    }

    private func change(_ change: (inout SearchFilters) -> Void) {
        var filters = filters
        change(&filters)
        onChange(filters)
    }
}

extension SearchFilters {
    /// The range of days, either end of which may be open; nil for any.
    var days: String? {
        let format = Date.FormatStyle.clock.day().month(.abbreviated).year()
        return switch (from?.formatted(format), to?.formatted(format)) {
        case (let from?, let to?): from == to ? from : String(localized: .searchDatesRange(from, to))
        case (let from?, nil): String(localized: .searchDatesFrom(from))
        case (nil, let to?): String(localized: .searchDatesTo(to))
        case (nil, nil): nil
        }
    }
}

extension LabelFilter {
    /// The stars that are asked for; nil for any.
    var starsText: LocalizedStringResource? { isUnrated ? .searchUnrated : stars.map { .searchStarsFrom(Int($0)) } }
}

extension PhotoCollection {
    private static let known: [PhotoCollection] = [
        .recentlyAdded, .recentlyEdited, .takenByMe, .videos, .livePhotos, .selfies, .panoramas, .bursts, .screenshots, .raw,
    ]
    /// Those the server has to recognise.
    private static let recognized: [PhotoCollection] = [.documents, .receipts, .handwriting, .illustrations, .qrCodes]

    /// What can be chosen, and what was while the server still offered it.
    static func offered(withContents: Bool, chosen: PhotoCollection?) -> [PhotoCollection] {
        known + recognized.filter { withContents || $0 == chosen }
    }

    var name: LocalizedStringResource {
        switch self {
        case .recentlyAdded: .collectionRecentlyAdded
        case .recentlyEdited: .collectionRecentlyEdited
        case .takenByMe: .collectionTakenByMe
        case .videos: .collectionVideos
        case .livePhotos: .collectionLivePhotos
        case .selfies: .collectionSelfies
        case .panoramas: .collectionPanoramas
        case .bursts: .collectionBursts
        case .screenshots: .collectionScreenshots
        case .raw: .collectionRaw
        case .documents: .collectionDocuments
        case .receipts: .collectionReceipts
        case .handwriting: .collectionHandwriting
        case .illustrations: .collectionIllustrations
        case .qrCodes: .collectionQrCodes
        }
    }
}

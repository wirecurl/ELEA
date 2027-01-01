import EleaEngine
import SwiftUI

/// Finds photos and videos by what they show, what is written in them and what is known of them.
struct SearchScreen: View {
    private enum Sheet: Identifiable {
        case people, place, dates, labels

        var id: Self { self }
    }

    /// The most characters the server takes.
    private static let longest = 300

    let session: Session
    let selection: Selection
    let returns: Int

    @State private var search: OpenSearch?
    @State private var loader: PictureLoader?
    @State private var text = ""
    /// Whether the person is at the text, with the earlier ones to choose from.
    @State private var isEditing = false
    /// Each search begins at the top.
    @State private var searches = 0
    @State private var sheet: Sheet?
    @State private var barHeight: CGFloat = 0
    @FocusState private var isFocused: Bool
    @Environment(\.floatingOffset) private var floatingOffset
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        ZStack(alignment: .top) {
            Palette.page.ignoresSafeArea()
            if let search, let loader {
                results(of: search, loader: loader)
                bar(for: search).onGeometryChange(for: CGFloat.self) {
                    $0.size.height
                } action: {
                    barHeight = $0
                }
            }
        }
        .animation(reduceMotion ? nil : .smooth(duration: 0.25), value: isEditing)
        .selectionBar(selection, of: search, session: session)
        .task {
            guard search == nil, let pictures = try? session.pictures else { return }
            loader = PictureLoader(source: pictures)
            search = try? session.openSearch()
        }
        .onChange(of: returns) { isFocused = true }
        .onChange(of: session.library.isRefreshing) { _, isRefreshing in if !isRefreshing { loader?.retry() } }
        .sheet(item: $sheet) { sheet in if let search { page(for: sheet, of: search) } }
    }

    private func results(of search: OpenSearch, loader: PictureLoader) -> some View {
        PhotoGrid(
            timeline: isEditing ? Timeline() : search.timeline ?? Timeline(),
            loader: loader,
            selection: selection,
            returns: returns + searches,
            bars: PhotoGridBars(top: barHeight, bottom: floatingOffset + FloatingBar.height),
            isHeaderGone: .constant(false),
            onOpen: { key, grid in grid.open(key, of: search, session: session) },
            onRefresh: {
                session.refresh()
                search.again()
            },
            onReach: search.reach
        ) {
            VStack(alignment: .leading, spacing: 8) {
                FilterChips(filters: search.filters, offers: search.offers) {
                    narrow(to: $0)
                } onAsk: {
                    sheet =
                        switch $0 {
                        case .people: .people
                        case .place: .place
                        case .dates: .dates
                        case .labels: .labels
                        }
                }
                if isEditing || !search.isSet {
                    RecentTexts(recent: session.recentSearches) { find($0) }
                } else if let absence = search.absence {
                    AbsenceOfPhotos(
                        absence: absence,
                        isByText: !search.text.isEmpty,
                        onClear: search.filters.isSet ? { narrow(to: SearchFilters()) } : nil,
                        onRetry: search.retry
                    )
                } else {
                    ResultCount(search: search)
                }
            }
            .padding(.top, 8)
        }
        .ignoresSafeArea()
        .overlay(alignment: .bottom) {
            if !isEditing, !selection.isActive, search.timeline?.isEmpty == false {
                MoreNote(search: search).padding(.bottom, floatingOffset + FloatingBar.height + 12)
            }
        }
    }

    private func bar(for search: OpenSearch) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            if !isEditing, !search.isSet {
                LargeTitle(text: Text(.search)).padding(.horizontal, Metrics.titleMargin - Metrics.pageMargin).transition(.opacity)
            }
            HStack(spacing: 8) {
                field(for: search)
                if isEditing {
                    IconAction(icon: .lucideX, name: .cancel) { stop(search) }.floatingActions(padding: 0)
                } else if search.timeline?.isEmpty == false {
                    IconAction(icon: .lucideCircleCheck, name: .select) { selection.begin() }.floatingActions(padding: 0)
                }
            }
            .disabled(selection.isActive)
        }
        .padding(.horizontal, Metrics.pageMargin)
        .padding(.top, 12)
        .padding(.bottom, 4)
        .background {
            // What scrolls goes under the bar without a hard edge.
            LinearGradient(
                stops: [.init(color: Palette.page, location: 0.6), .init(color: Palette.page.opacity(0), location: 1)],
                startPoint: .top,
                endPoint: .bottom
            )
            .ignoresSafeArea(edges: .top)
        }
    }

    private func field(for search: OpenSearch) -> some View {
        HStack(spacing: 10) {
            Lucide(.lucideSearch, size: 20).foregroundStyle(Palette.secondaryText)
            TextField(text: $text) { Text(.searchLabel).foregroundStyle(Palette.secondaryText) }
                .textFieldStyle(.plain)
                .type(.bodyLarge)
                .foregroundStyle(Palette.text)
                .focused($isFocused)
                .submitLabel(.search)
                .onSubmit { find(text) }
                .onChange(of: text) { if text.unicodeScalars.count > Self.longest { text = text.prefix(ofScalars: Self.longest) } }
                .onChange(of: isFocused) { if isFocused { isEditing = true } }
            if !text.isEmpty {
                Button {
                    text = ""
                    // While the text is still being typed only the field is cleared.
                    if !isEditing { search.ask(for: "", search.filters) }
                } label: {
                    Lucide(.lucideCircleX, size: 18).foregroundStyle(Palette.secondaryText).frame(width: 40, height: 46).contentShape(.rect)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(Text(.searchClearText))
            }
        }
        .padding(.leading, 16)
        .padding(.trailing, text.isEmpty ? 16 : 4)
        .frame(minHeight: 46)
        .glassEffect(.regular.interactive(), in: .capsule)
        .contentShape(.capsule)
        .onTapGesture { isFocused = true }
    }

    @ViewBuilder
    private func page(for sheet: Sheet, of search: OpenSearch) -> some View {
        let filters = search.filters
        switch sheet {
        case .people:
            PeopleSheet(
                session: session,
                library: filters.library,
                tellsShared: search.offers?.hasSharedLibrary == true && filters.library == .all,
                chosen: filters.people
            ) { people in
                narrow { $0.people = people }
            }
        case .place:
            PlaceSheet(session: session, library: filters.library, chosen: filters.place) { place in narrow { $0.place = place } }
        case .dates:
            DatesSheet(from: filters.from, to: filters.to) { from, to in narrow { ($0.from, $0.to) = (from, to) } }
        case .labels:
            LabelsSheet(session: session, filter: filters.labels) { labels in narrow { $0.labels = labels } }
        }
    }

    private func narrow(_ change: (inout SearchFilters) -> Void) {
        guard var filters = search?.filters else { return }
        change(&filters)
        narrow(to: filters)
    }

    /// A filter chosen while a text is being typed goes with that text, and shows at once what it finds.
    private func narrow(to filters: SearchFilters) {
        find(isEditing ? text : search?.text ?? "", filters)
    }

    private func find(_ text: String, _ filters: SearchFilters? = nil) {
        guard let search else { return }
        search.ask(for: text, filters ?? search.filters)
        if !search.text.isEmpty { session.recentSearches.remember(search.text) }
        searches += 1
        stop(search)
    }

    /// Goes back to what was searched for.
    private func stop(_ search: OpenSearch) {
        text = search.text
        isFocused = false
        isEditing = false
    }
}

/// How many were found, and why only texts were searched if so.
private struct ResultCount: View {
    let search: OpenSearch

    var body: some View {
        let text = [count, limits].compactMap(\.self).joined(separator: "\n")
        Text(verbatim: text)
            .type(.bodyMedium)
            .foregroundStyle(Palette.secondaryText)
            .padding(.horizontal, Metrics.titleMargin)
            .padding(.bottom, 8)
            .frame(maxWidth: .infinity, alignment: .leading)
            .onChange(of: text, initial: true) { AccessibilityNotification.Announcement(text).post() }
    }

    private var count: String? {
        guard let count = search.count else { return nil }
        let unknown = search.unknown > 0 ? String(localized: .searchUnknown(search.unknown)) : nil
        return [String(localized: .photoCount(count)), unknown].compactMap(\.self).joined(separator: " · ")
    }

    private var limits: String? {
        switch search.pictures {
        case .searched: nil
        case .disabled: String(localized: .searchOnlyTextDisabled)
        case .notReady: String(localized: .searchOnlyTextNotReady)
        case .unavailable: String(localized: .searchOnlyTextUnavailable)
        }
    }
}

/// At the end of the results: that more are on their way, or why not.
private struct MoreNote: View {
    let search: OpenSearch

    var body: some View {
        if let problem = search.problem {
            FloatingNote(text: Text(verbatim: problem.message), onRetry: search.retry)
        } else if search.isAsking, search.isAtEnd {
            FloatingNote(text: Text(.searchLoadingMore))
        }
    }
}

private struct RecentTexts: View {
    let recent: RecentSearches
    let onFind: (String) -> Void

    var body: some View {
        Group {
            if recent.texts.isEmpty {
                EmptyState(icon: .lucideSearch, title: .searchStartTitle, text: .searchStartText)
                    .padding(.top, 24)
                    .frame(maxWidth: .infinity)
            } else {
                CardSection(title: Text(.searchRecent)) {
                    ForEach(recent.texts, id: \.self) { text in
                        HStack(spacing: 0) {
                            Button {
                                onFind(text)
                            } label: {
                                RowText(icon: .lucideRotateCcwClock, title: Text(verbatim: text)).cardRow()
                            }
                            .buttonStyle(PressedRowStyle())
                            IconAction(icon: .lucideX, name: .searchForget(text)) { recent.forget(text) }.padding(.trailing, 5)
                        }
                    }
                }
                .padding(.horizontal, Metrics.pageMargin)
            }
        }
        .padding(.top, 8)
        .readableWidth()
    }
}

/// Why there are no photos to see.
private struct AbsenceOfPhotos: View {
    let absence: OpenSearch.Absence
    let isByText: Bool
    /// Takes the filters back, if there are any.
    let onClear: (() -> Void)?
    let onRetry: () -> Void

    var body: some View {
        Group {
            switch absence {
            case .loading: ProgressView().padding(.top, 40).accessibilityLabel(Text(.searchLoading))
            case .unknown: EmptyState(icon: .lucideCloudOff, title: .searchUnknownTitle, text: .searchUnknownText)
            case .nothing:
                VStack(spacing: 0) {
                    EmptyState(icon: .lucideSearchX, title: .searchEmptyTitle, text: isByText ? .searchEmptyText : .searchEmptyFilters)
                    if let onClear { QuietButton(title: .searchClearFilters, action: onClear) }
                }
            case .failure(let problem):
                let words = problem.wordsOfSearch
                VStack(spacing: 0) {
                    EmptyState(icon: words.icon, title: words.title, text: words.text)
                    QuietButton(title: .retry, action: onRetry)
                }
            }
        }
        .padding(.top, 32)
        .frame(maxWidth: .infinity)
    }
}

private extension Problem {
    /// Why a search found nothing.
    @MainActor var wordsOfSearch: (icon: ImageResource, title: LocalizedStringResource, text: LocalizedStringResource) {
        switch self {
        case .Unreachable, .UnreachableNearby, .TimedOut: (.lucideCloudOff, .searchOfflineTitle, .searchOfflineText)
        case .SearchDisabled: (.lucideSearchSlash, .searchDisabledTitle, .searchDisabledText)
        case .SearchNotReady: (.lucideHourglass, .searchNotReadyTitle, .searchNotReadyText)
        case .SearchUnavailable: (.lucideCloudOff, .searchUnavailableTitle, .searchUnavailableText)
        default: (.lucideCloudOff, .searchFailedTitle, .problemOther)
        }
    }
}

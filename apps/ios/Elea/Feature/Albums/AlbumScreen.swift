import EleaEngine
import SwiftUI

/// The photos and videos of an album.
struct AlbumScreen: View {
    let id: String
    let session: Session
    let onEnd: () -> Void

    @State private var open: OpenAlbum?
    @State private var loader: PictureLoader?
    @State private var dealings: AlbumDealings
    @State private var selection = Selection()
    @State private var isHeaderGone = false
    @Environment(\.statusBarHeight) private var statusBarHeight

    init(id: String, session: Session, onEnd: @escaping () -> Void) {
        self.id = id
        self.session = session
        self.onEnd = onEnd
        _dealings = State(initialValue: AlbumDealings(session: session))
    }

    private var album: Album? { session.albums.state[id] }

    var body: some View {
        GeometryReader { page in
            content(under: page.safeAreaInsets.top - statusBarHeight)
        }
        .background(Palette.page)
        .pageTitle(Text(verbatim: album?.name ?? ""), isShown: isHeaderGone)
        // The grid shades what is under it itself.
        .toolbarBackgroundVisibility(.hidden, for: .navigationBar)
        .toolbar {
            if let album, !selection.isActive {
                ToolbarItemGroup(placement: .topBarTrailing) {
                    if album.count > 1, let open { AlbumOrderMenu(open: open, dealings: dealings) }
                    BarMenu(icon: .lucideEllipsisVertical, name: .albumActions) {
                        if open?.timeline?.isEmpty == false {
                            MenuAction(icon: .lucideCircleCheck, name: .select) { selection.begin() }
                            Divider()
                        }
                        AlbumActions(album: album, dealings: dealings)
                    }
                }
            }
        }
        .selectionBar(selection, of: open, session: session)
        .albumQuestions(dealings, onEnd: onEnd)
        .task {
            await session.albums.want()
            guard open == nil, let pictures = try? session.pictures else { return }
            loader = PictureLoader(source: pictures)
            open = try? session.albums.open(id)
        }
        .onChange(of: session.library.isRefreshing) { _, isRefreshing in if !isRefreshing { loader?.retry() } }
    }

    @ViewBuilder
    private func content(under bar: CGFloat) -> some View {
        if let album, let open, let loader, let timeline = open.timeline, !timeline.isEmpty {
            PhotoGrid(
                timeline: timeline,
                loader: loader,
                selection: selection,
                returns: 0,
                bars: PhotoGridBars(top: bar),
                isHeaderGone: $isHeaderGone,
                onOpen: { key, grid in grid.open(key, of: open, session: session) },
                onRefresh: refresh
            ) {
                AlbumHeader(album: album, open: open)
            }
            .ignoresSafeArea()
        } else {
            ScrollView {
                VStack(spacing: 24) {
                    if let album {
                        AlbumHeader(album: album, open: open)
                        if let open, open.timeline != nil { absence(of: album, open) }
                    } else if session.albums.state.all != nil {
                        EmptyState(icon: .lucideSquareLibrary, title: .albumNotFoundTitle, text: .albumNotFoundText).padding(.top, 48)
                    }
                }
                .readableWidth()
            }
            .refreshable { refresh() }
        }
    }

    /// In place of the photos where there are none.
    @ViewBuilder
    private func absence(of album: Album, _ open: OpenAlbum) -> some View {
        if album.isRead {
            Group {
                if album.isSmart {
                    let text: LocalizedStringResource = album.role == .owner ? .smartEmptyText : .smartEmptyShared
                    EmptyState(icon: .lucideZap, title: .smartEmptyTitle, text: text)
                } else {
                    let text: LocalizedStringResource = album.role == .viewer ? .albumEmptyShared : .albumEmptyText
                    EmptyState(icon: .lucideImages, title: .albumEmptyTitle, text: text)
                }
            }
            .padding(.top, 48)
        } else if open.problem != nil {
            VStack(spacing: 0) {
                EmptyState(icon: .lucideCloudOff, title: .albumNotLoadedTitle, text: .albumNotLoadedText)
                QuietButton(title: .retry) { open.retry() }
            }
            .padding(.top, 48)
        } else {
            ProgressView().padding(.top, 72)
        }
    }

    private func refresh() {
        session.refresh()
        open?.retry()
    }
}

private struct AlbumHeader: View {
    let album: Album
    let open: OpenAlbum?

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            LargeTitle(text: Text(verbatim: album.name))
            Text(verbatim: ([String(localized: .photoCount(Int(album.count)))] + album.about).joined(separator: " · "))
                .type(.bodyMedium)
                .foregroundStyle(Palette.secondaryText)
            if album.lacksCriteria {
                Text(.smartCriteriaGoneText).type(.bodyMedium).foregroundStyle(Palette.error)
            }
            if album.isRead, open?.problem != nil {
                Text(.albumReadFailed).type(.bodyMedium).foregroundStyle(Palette.secondaryText)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, Metrics.titleMargin)
        .padding(.top, 12)
        .padding(.bottom, open?.timeline?.hasMonths == false ? 16 : 4)
    }
}

/// What the album goes by on this device.
private struct AlbumOrderMenu: View {
    let open: OpenAlbum
    let dealings: AlbumDealings

    private static let options: [(value: AlbumOrder, label: LocalizedStringResource, icon: ImageResource)] = [
        (.oldest, .sortOldest, .lucideCalendarArrowUp),
        (.newest, .sortNewest, .lucideCalendarArrowDown),
        (.added, .sortAdded, .lucideClockPlus),
    ]

    var body: some View {
        BarMenu(icon: .lucideArrowUpDown, name: .sortLabel) {
            Picker(selection: chosen) {
                ForEach(Self.options, id: \.value) { option in
                    Label {
                        Text(option.label)
                    } icon: {
                        Image(option.icon)
                    }
                    .tag(option.value)
                }
            } label: {
                Text(.sortLabel)
            }
            .pickerStyle(.inline)
        }
    }

    private var chosen: Binding<AlbumOrder> {
        Binding {
            open.order
        } set: { order in
            Task {
                do throws(Problem) { try await open.show(by: order) } catch { dealings.problem = error }
            }
        }
    }
}

import EleaEngine
import SwiftUI

/// The albums of who is signed in and those shared with them.
struct AlbumsScreen: View {
    let session: Session
    /// The album that is open, if any.
    @Binding var route: [String]
    let returns: Int

    @State private var dealings: AlbumDealings

    init(session: Session, route: Binding<[String]>, returns: Int) {
        self.session = session
        _route = route
        self.returns = returns
        _dealings = State(initialValue: AlbumDealings(session: session))
    }

    private var albums: [Album]? { session.albums.state.all }

    var body: some View {
        NavigationStack(path: $route) {
            TitlePage(title: .albums, returns: returns, isRefreshing: session.library.isRefreshing) {
                VStack(spacing: 24) {
                    LibraryProblem(library: session.library)
                    // Reading them takes a moment too short for anything in their place.
                    if let albums {
                        if albums.isEmpty {
                            EmptyState(icon: .lucideSquareLibrary, title: .albumsEmptyTitle, text: .albumsEmptyText).padding(.top, 48)
                        } else {
                            grid(of: albums)
                        }
                    }
                }
            } actions: {
                IconAction(icon: .lucidePlus, name: .albumNew) { dealings.ask(.create) }
            }
            .refreshable { session.refresh() }
            .navigationTitle(Text(.albums))
            .albumQuestions(dealings) { route.append($0) }
            .navigationDestination(for: String.self) { id in
                AlbumScreen(id: id, session: session) { route.removeAll() }
            }
        }
        .task { await session.albums.want() }
    }

    private func grid(of albums: [Album]) -> some View {
        LazyVGrid(columns: [GridItem(.adaptive(minimum: 150), spacing: 16, alignment: .top)], spacing: 20) {
            ForEach(albums, id: \.id) { album in
                Button {
                    route.append(album.id)
                } label: {
                    AlbumTile(album: album, session: session)
                }
                .buttonStyle(PressedTileStyle())
                .contextMenu { AlbumActions(album: album, dealings: dealings) }
                .tint(Palette.text)
            }
        }
        .padding(.horizontal, Metrics.titleMargin - Metrics.pageMargin)
    }
}

private struct AlbumTile: View {
    let album: Album
    let session: Session

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            AlbumCover(cover: album.cover, session: session).padding(.bottom, 6)
            Text(verbatim: album.name).type(.titleMedium).foregroundStyle(Palette.text).lineLimit(2)
            Text(.photoCount(Int(album.count))).type(.bodySmall).foregroundStyle(Palette.secondaryText)
            ForEach(album.about, id: \.self) { Text(verbatim: $0).type(.bodySmall).foregroundStyle(Palette.secondaryText) }
            if album.lacksCriteria { Text(.smartCriteriaGone).type(.bodySmall).foregroundStyle(Palette.error) }
        }
        .multilineTextAlignment(.leading)
        .frame(maxWidth: .infinity, alignment: .leading)
        .contentShape(.rect)
        .accessibilityElement(children: .combine)
    }
}

private struct PressedTileStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label.opacity(configuration.isPressed ? 0.7 : 1)
    }
}

extension Album {
    /// Whose it is, who else sees it, and that it fills itself.
    var about: [String] {
        var parts: [String] = []
        if let owner {
            parts.append(String(localized: .albumSharedBy(owner)))
        } else if members > 0 {
            parts.append(String(localized: .albumSharedWith(Int(members))))
        }
        if isSmart { parts.append(String(localized: .albumSmart)) }
        return parts
    }
}

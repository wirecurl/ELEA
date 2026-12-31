import EleaEngine
import SwiftUI

struct PhotosScreen: View {
    let session: Session
    let selection: Selection
    let returns: Int

    @State private var isHeaderGone = false
    @State private var loader: PictureLoader?
    @Environment(\.floatingOffset) private var floatingOffset

    private var library: LibraryState { session.library }

    var body: some View {
        content
            .task { if loader == nil, let pictures = try? session.pictures { loader = PictureLoader(source: pictures) } }
            // Whatever the server did not give may be there now.
            .onChange(of: library.isRefreshing) { _, isRefreshing in if !isRefreshing { loader?.retry() } }
    }

    @ViewBuilder
    private var content: some View {
        if let timeline = library.timeline, !timeline.isEmpty, let loader {
            PhotoGrid(
                timeline: timeline,
                loader: loader,
                selection: selection,
                returns: returns,
                bars: PhotoGridBars(bottom: floatingOffset + FloatingBar.height),
                isHeaderGone: $isHeaderGone,
                onOpen: { key, grid in grid.open(key, of: library, session: session) },
                onRefresh: session.refresh
            ) {
                PhotosHeader(library: library)
            }
            .ignoresSafeArea()
            .titleCapsule(isShown: isHeaderGone) { TitleCapsule(text: Text(.photos)) }
            .overlay(alignment: .topTrailing) {
                if !selection.isActive {
                    IconAction(icon: .lucideCircleCheck, name: .select) { selection.begin() }
                        .floatingActions(padding: 0)
                        .padding(.trailing, 16)
                }
            }
            .selectionBar(selection, of: library, session: session)
            .background(Palette.page)
        } else {
            TitlePage(title: .photos, returns: returns) {
                VStack(spacing: 24) {
                    LibraryStatus(library: library)
                    if library.timeline?.isEmpty == true, !library.isRefreshing {
                        EmptyState(icon: .lucideImages, title: .photosEmptyTitle, text: .photosEmptyText).padding(.top, 48)
                    }
                }
            }
            .refreshable { session.refresh() }
        }
    }
}

private struct PhotosHeader: View {
    let library: LibraryState

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            LargeTitle(text: Text(.photos))
            if let count = library.timeline?.photos.count {
                Text(.photoCount(count)).type(.bodyMedium).foregroundStyle(Palette.secondaryText)
            }
            LibraryStatus(library: library)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, Metrics.titleMargin)
        .padding(.top, 12)
        .padding(.bottom, 4)
    }
}

/// Whether the library is being brought up to date, and why that did not work.
struct LibraryStatus: View {
    let library: LibraryState

    var body: some View {
        if library.isRefreshing {
            HStack(spacing: 10) {
                ProgressView().tint(Palette.secondaryText)
                Text(.refreshing).type(.bodyMedium).foregroundStyle(Palette.secondaryText)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        } else if let problem = library.problem {
            ProblemText(problem.message).frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}

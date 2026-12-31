import EleaEngine
import SwiftUI

/// The photo an album is shown by, as a square.
struct AlbumCover: View {
    let cover: Int64?
    let session: Session
    var radius = SegmentShape.outer

    /// Of `shown`, which stays until another one is there.
    @State private var shown: LoadedPicture?

    private struct Wish: Equatable {
        let key: Int64?
        let version: UInt32?
        /// Whatever the server did not give may be there after it.
        let isRefreshing: Bool
    }

    private var wish: Wish {
        let timeline = session.library.timeline
        let version = cover.flatMap { timeline?.index(of: $0) }.flatMap { timeline?.photos[$0].version }
        return Wish(key: cover, version: version, isRefreshing: session.library.isRefreshing)
    }

    var body: some View {
        Palette.card
            .aspectRatio(1, contentMode: .fit)
            .overlay {
                if cover != nil, let shown {
                    Image(uiImage: shown.image).resizable().scaledToFill()
                } else {
                    Lucide(.lucideImages, size: radius < SegmentShape.outer ? 18 : 28).foregroundStyle(Palette.secondaryText)
                }
            }
            .clipShape(.rect(cornerRadius: radius, style: .continuous))
            .accessibilityHidden(true)
            .task(id: wish) { await load() }
    }

    private func load() async {
        guard let cover, let pictures = try? session.pictures else { return }
        let kept = await pictures.kept(cover, .tile)
        guard !Task.isCancelled else { return }
        if let kept { shown = kept }
        if let kept, !kept.standsIn, wish.version == nil || kept.version == wish.version { return }
        let fetched = await pictures.fetched(cover, .tile)
        if !Task.isCancelled, let fetched { shown = fetched }
    }
}

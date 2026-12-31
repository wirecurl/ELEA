import EleaEngine
import SwiftUI

/// Asks which albums photos go to, one or several, and makes a new one on the way.
struct AddToAlbumSheet: View {
    let keys: [Int64]
    let session: Session
    var onAdd: () -> Void = {}

    /// More albums than fit on a screen are searched.
    private static let searchedFrom = 9

    @State private var chosen: Set<String> = []
    @State private var sought = ""
    @State private var problem: Problem?
    @State private var dealings: AlbumDealings
    @Environment(\.dismiss) private var dismiss

    init(keys: [Int64], session: Session, onAdd: @escaping () -> Void = {}) {
        self.keys = keys
        self.session = session
        self.onAdd = onAdd
        _dealings = State(initialValue: AlbumDealings(session: session))
    }

    private var albums: [Album] { session.albums.state.all?.filter(\.takesPhotos) ?? [] }

    var body: some View {
        let albums = albums
        let matching = albums.matching(sought)
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                Text(.albumAddTitle)
                    .type(.titleLarge)
                    .foregroundStyle(Palette.text)
                    .padding(.horizontal, Metrics.titleMargin - Metrics.pageMargin)
                    .accessibilityAddTraits(.isHeader)
                if albums.count >= Self.searchedFrom {
                    FormField(label: .albumSearch) { TextField(text: $sought) { Text(.albumSearch) }.submitLabel(.done) }
                }
                Segments {
                    Button {
                        dealings.ask(.create)
                    } label: {
                        RowText(icon: .lucidePlus, title: Text(.albumNew), color: Palette.accent).cardRow()
                    }
                    .buttonStyle(PressedRowStyle())
                    ForEach(matching, id: \.id) { album in
                        AlbumChoice(album: album, isChosen: chosen.contains(album.id), session: session) {
                            chosen.formSymmetricDifference([album.id])
                        }
                    }
                }
                if matching.isEmpty, !albums.isEmpty {
                    Text(.albumSearchEmpty)
                        .type(.bodyMedium)
                        .foregroundStyle(Palette.secondaryText)
                        .padding(.horizontal, Metrics.titleMargin - Metrics.pageMargin)
                }
                if let problem { ProblemText(problem.message) }
            }
            .padding(.horizontal, Metrics.pageMargin)
            .padding(.vertical, 24)
        }
        .safeAreaInset(edge: .bottom, spacing: 0) {
            if !albums.isEmpty {
                ActionButton(title: .albumAdd) { Task { await add(to: albums.filter { chosen.contains($0.id) }) } }
                    .disabled(chosen.isEmpty)
                    .padding(.horizontal, Metrics.titleMargin)
                    .padding(.vertical, 8)
                    .background(Palette.page)
            }
        }
        .background(Palette.page)
        .presentationDetents([.medium, .large])
        .presentationDragIndicator(.visible)
        .albumQuestions(dealings, create: .albumCreateAndAdd) { id in
            Task { await add(to: self.albums.filter { chosen.contains($0.id) || $0.id == id }) }
        }
        .task { await session.albums.want() }
    }

    private func add(to albums: [Album]) async {
        do throws(Problem) {
            try await session.add(keys, to: albums)
            onAdd()
            dismiss()
        } catch {
            problem = error
        }
    }
}

private struct AlbumChoice: View {
    let album: Album
    let isChosen: Bool
    let session: Session
    let onToggle: () -> Void

    var body: some View {
        Button(action: onToggle) {
            HStack(spacing: 14) {
                AlbumCover(cover: album.cover, session: session, radius: 10).frame(width: 48)
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: album.name).type(.titleMedium).foregroundStyle(Palette.text).lineLimit(2)
                    Text(verbatim: ([String(localized: .photoCount(Int(album.count)))] + album.about).joined(separator: " · "))
                        .type(.bodySmall)
                        .foregroundStyle(Palette.secondaryText)
                }
                .multilineTextAlignment(.leading)
                .frame(maxWidth: .infinity, alignment: .leading)
                // Its room is always there, so the text stays as it is when an album is chosen.
                Lucide(.lucideCircleCheck).foregroundStyle(Palette.accent).opacity(isChosen ? 1 : 0)
            }
            .cardRow()
        }
        .buttonStyle(PressedRowStyle())
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(isChosen ? .isSelected : [])
    }
}

extension Album {
    /// Whether the user can add photos to it.
    var takesPhotos: Bool { !isSmart && role != .viewer }
}

extension [Album] {
    /// Those whose name has what is `sought`, whatever its case and accents.
    func matching(_ sought: String) -> [Album] {
        let sought = sought.trimmingCharacters(in: .whitespacesAndNewlines)
        return sought.isEmpty ? self : filter { $0.name.localizedStandardContains(sought) }
    }
}

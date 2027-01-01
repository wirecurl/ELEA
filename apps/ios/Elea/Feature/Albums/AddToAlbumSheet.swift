import EleaEngine
import SwiftUI

/// Asks which albums photos go to, one or several, and makes a new one on the way.
struct AddToAlbumSheet: View {
    let keys: [Int64]
    let session: Session
    var onAdd: () -> Void = {}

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
        SheetPage(title: .albumAddTitle) {
            ChoiceField(label: .albumSearch, count: albums.count, text: $sought)
            Segments {
                Button {
                    dealings.ask(.create)
                } label: {
                    RowText(icon: .lucidePlus, title: Text(.albumNew), color: Palette.accent).cardRow()
                }
                .buttonStyle(PressedRowStyle())
                ForEach(matching, id: \.id) { album in
                    CheckRow(
                        title: Text(verbatim: album.name),
                        detail: Text(verbatim: ([String(localized: .photoCount(Int(album.count)))] + album.about).joined(separator: " · ")),
                        isChosen: chosen.contains(album.id)
                    ) {
                        chosen.formSymmetricDifference([album.id])
                    } picture: {
                        AlbumCover(cover: album.cover, session: session, radius: 10).frame(width: 48)
                    }
                }
            }
            if matching.isEmpty, !albums.isEmpty { SheetText(.albumSearchEmpty) }
            if let problem { ProblemText(problem.message) }
        } footer: {
            if !albums.isEmpty {
                ActionButton(title: .albumAdd) { Task { await add(to: albums.filter { chosen.contains($0.id) }) } }
                    .disabled(chosen.isEmpty)
            }
        }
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

extension Album {
    /// Whether the user can add photos to it.
    var takesPhotos: Bool { !isSmart && role != .viewer }
}

extension [Album] {
    /// Those whose name has what is `sought`, whatever its case and accents.
    func matching(_ sought: String) -> [Album] { filter { sought.isFound(in: $0.name) } }
}

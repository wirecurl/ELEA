import EleaEngine
import SwiftUI

/// What can be done with an album as a whole.
struct AlbumActions: View {
    let album: Album
    let dealings: AlbumDealings

    var body: some View {
        if album.role == .owner {
            MenuAction(icon: .lucidePencil, name: .albumRename) { dealings.ask(.rename(album)) }
            Divider()
            MenuAction(icon: .lucideTrash2, name: .albumDelete, role: .destructive) { dealings.ask(.delete(album)) }
        } else {
            MenuAction(icon: .lucideLogOut, name: .albumLeave, role: .destructive) { dealings.ask(.leave(album)) }
        }
    }
}

extension View {
    /// Asks what `dealings` has to ask, with `create` on the button that makes a new album. `onCreate` gets the id of a new album, and `onEnd` is told of one that is gone.
    func albumQuestions(
        _ dealings: AlbumDealings,
        create: LocalizedStringResource = .albumCreate,
        onCreate: @escaping (String) -> Void = { _ in },
        onEnd: @escaping () -> Void = {}
    ) -> some View {
        modifier(AlbumQuestions(dealings: dealings, create: create, onCreate: onCreate, onEnd: onEnd))
    }
}

private struct AlbumQuestions: ViewModifier {
    @Bindable var dealings: AlbumDealings
    let create: LocalizedStringResource
    let onCreate: (String) -> Void
    let onEnd: () -> Void

    func body(content: Content) -> some View {
        content
            // The answers go by what was asked: by then the alert is gone, and with it the question.
            .alert(Text(dealings.question == .create ? .albumNew : .albumRenameTitle), isPresented: isNaming, presenting: naming) {
                question in
                TextField(text: $dealings.name) { Text(.name) }
                Button {
                    Task { await name(for: question) }
                } label: {
                    Text(question == .create ? create : .albumRename)
                }
                .disabled(!dealings.isNamed)
                cancel
            }
            .alert(endTitle, isPresented: isEnding, presenting: ended) { album in
                Button(role: .destructive) {
                    Task { if await dealings.end(album) { onEnd() } }
                } label: {
                    Text(album.role == .owner ? .albumDelete : .albumLeave)
                }
                cancel
            } message: { album in
                if album.role != .owner {
                    Text(.albumLeaveText)
                } else if album.members > 0 {
                    Text(verbatim: String(localized: .albumDeleteText) + " " + String(localized: .albumDeleteShared))
                } else {
                    Text(.albumDeleteText)
                }
            }
            .alert(Text(.notDone), isPresented: hasProblem, presenting: dealings.problem) { _ in
                Button {
                } label: {
                    Text(.ok)
                }
            } message: {
                Text(verbatim: $0.message)
            }
    }

    private var cancel: some View {
        Button(role: .cancel) {
        } label: {
            Text(.cancel)
        }
    }

    private var naming: AlbumDealings.Question? { ended == nil ? dealings.question : nil }

    private var ended: Album? {
        switch dealings.question {
        case .delete(let album), .leave(let album): album
        case .create, .rename, nil: nil
        }
    }

    private var endTitle: Text {
        guard let ended else { return Text(verbatim: "") }
        return Text(ended.role == .owner ? .albumDeleteTitle(ended.name) : .albumLeaveTitle(ended.name))
    }

    private var isNaming: Binding<Bool> { asks(ended == nil) }
    private var isEnding: Binding<Bool> { asks(ended != nil) }

    private func asks(_ isThis: Bool) -> Binding<Bool> {
        Binding {
            dealings.question != nil && isThis
        } set: {
            if !$0 { dealings.dismiss() }
        }
    }

    private var hasProblem: Binding<Bool> {
        Binding {
            dealings.problem != nil
        } set: {
            if !$0 { dealings.problem = nil }
        }
    }

    private func name(for question: AlbumDealings.Question) async {
        if case .rename(let album) = question {
            await dealings.rename(album)
        } else if let id = await dealings.create() {
            onCreate(id)
        }
    }
}

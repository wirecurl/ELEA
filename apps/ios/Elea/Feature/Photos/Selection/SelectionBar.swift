import EleaEngine
import SwiftUI

/// In place of the tabs while photos are picked: how many, and what can be done with them.
struct SelectionBar: View {
    let selection: Selection
    let photos: any PhotoSet
    let session: Session

    @State private var isAdding = false
    @State private var isAsking = false
    @State private var dealings: PeopleDealings

    init(selection: Selection, photos: any PhotoSet, session: Session) {
        self.selection = selection
        self.photos = photos
        self.session = session
        _dealings = State(initialValue: PeopleDealings(session: session))
    }

    private var person: Person? { photos.person.flatMap { session.people.state[$0] } }
    private var album: Album? { photos.album.flatMap { session.albums.state[$0] } }

    var body: some View {
        let picked = Picked(selection.keys, in: photos.timeline ?? Timeline())
        HStack(spacing: 0) {
            IconAction(icon: .lucideX, name: .selectionClear, action: selection.end)
            Text(.selectionCount(picked.keys.count))
                .type(.labelLarge)
                .foregroundStyle(Palette.text)
                .lineLimit(1)
                .minimumScaleFactor(0.7)
                .contentTransition(.numericText())
                .padding(.trailing, 8)
                .frame(maxWidth: .infinity, alignment: .leading)
            Group { actions(for: picked) }.disabled(picked.isEmpty)
        }
        .floatingActions()
        .frame(maxWidth: 420)
        .padding(.horizontal, Metrics.pageMargin)
        .sensoryFeedback(.selection, trigger: selection.keys.count)
        .sheet(isPresented: $isAdding) { AddToAlbumSheet(keys: picked.keys, session: session, onAdd: selection.end) }
        .trashQuestion(isPresented: $isAsking, count: picked.count, isShared: picked.hasShared) {
            act { () throws(Problem) in try await session.trash(picked.keys, stacksIn: photos.scope) }
        }
        .peopleQuestions(dealings, onPlaced: selection.end)
        .onChange(of: photos.timeline) { _, timeline in if let timeline { selection.keep(in: timeline) } }
    }

    @ViewBuilder
    private func actions(for picked: Picked) -> some View {
        if !picked.hasAlbumOnly {
            let isFavorite = !picked.isEmpty && picked.areFavorites
            IconAction(icon: isFavorite ? .lucideHeartFilled : .lucideHeart, name: isFavorite ? .favoriteRemove : .favoriteAdd) {
                act { () throws(Problem) in try await session.setFavorite(picked.keys, !isFavorite) }
            }
            IconAction(icon: .lucideSquarePlus, name: .albumAddTitle) { isAdding = true }
        }
        if let album, !album.isSmart {
            IconAction(icon: .lucideImageMinus, name: .albumRemove) {
                guard picked.areRemovable else { return session.notices.tell(String(localized: .albumRemoveForbidden)) }
                act { () throws(Problem) in try await session.remove(picked.keys, from: album.id) }
            }
        }
        if let person {
            IconMenu(icon: .lucideUserX, name: .personNotHere) {
                CorrectionActions(person: person, photos: picked.count, dealings: dealings, onRemove: selection.end) {
                    .inPhotos(person: person.id, keys: picked.keys)
                }
            }
        }
        if !picked.hasAlbumOnly {
            IconAction(icon: .lucideTrash2, name: .trashMove) { isAsking = true }
        }
    }

    /// Ends the selection once it is done; what prevents that is told.
    private func act(_ action: @escaping () async throws(Problem) -> Void) {
        Task {
            do throws(Problem) {
                try await action()
                selection.end()
            } catch {
                session.notices.tell(error.message)
            }
        }
    }
}

extension View {
    /// Asks before photos go to the trash.
    func trashQuestion(isPresented: Binding<Bool>, count: Int = 1, isShared: Bool, onConfirm: @escaping () -> Void) -> some View {
        alert(Text(count == 1 ? .trashTitle : .trashTitleSeveral(count)), isPresented: isPresented) {
            Button(role: .destructive, action: onConfirm) { Text(.trashMove) }
            Button(role: .cancel) {
            } label: {
                Text(.cancel)
            }
        } message: {
            Text(isShared ? .trashTextShared : .trashText)
        }
    }

    /// Floats `SelectionBar` over the bottom of a page while its photos are picked.
    func selectionBar(_ selection: Selection, of photos: (any PhotoSet)?, session: Session) -> some View {
        modifier(FloatingSelection(selection: selection, photos: photos, session: session))
    }
}

private struct FloatingSelection: ViewModifier {
    let selection: Selection
    let photos: (any PhotoSet)?
    let session: Session
    @Environment(\.floatingOffset) private var floatingOffset
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    func body(content: Content) -> some View {
        content
            .overlay(alignment: .bottom) {
                if selection.isActive, let photos {
                    SelectionBar(selection: selection, photos: photos, session: session)
                        .padding(.bottom, floatingOffset)
                        .transition(reduceMotion ? .opacity : .opacity.combined(with: .offset(y: 40)))
                }
            }
            .animation(reduceMotion ? nil : .smooth(duration: 0.3), value: selection.isActive)
    }
}

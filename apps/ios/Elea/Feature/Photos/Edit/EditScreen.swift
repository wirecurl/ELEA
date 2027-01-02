import EleaEngine
import SwiftUI

/// Edits a photo over the whole screen.
struct EditScreen: View {
    let photo: Photo
    let session: Session
    @Environment(\.dismiss) private var dismiss
    @Environment(\.displayScale) private var displayScale
    @State private var editing: PhotoEditing?

    var body: some View {
        ZStack {
            Palette.page.ignoresSafeArea()
            switch editing?.state {
            case .ready(let desk): EditPage(desk: desk, onClose: { dismiss() })
            case .locked(let lock): LockedPage(photo: photo, session: session, lock: lock, onRetry: open) { dismiss() }
            case .failed(let problem):
                ClosedPage(onClose: { dismiss() }) { Absence(text: Text(verbatim: problem.onOpening), onRetry: open) }
            case .undrawn:
                ClosedPage(onClose: { dismiss() }) { Absence(text: Text(.editNotDrawn), onRetry: open) }
            case .opening, nil:
                ClosedPage(onClose: { dismiss() }) { ProgressView() }
            }
        }
        .task {
            guard editing == nil else { return }
            editing = PhotoEditing(photo, session: session, side: UInt32(LookTile.most * displayScale))
            await editing?.open()
        }
        .onDisappear { editing?.close() }
    }

    private func open() { Task { await editing?.open() } }
}

private extension Problem {
    /// Why a photo does not open to be edited.
    var onOpening: String {
        switch self {
        case .Unreachable, .UnreachableNearby: String(localized: .editMissing)
        default: message
        }
    }
}

/// Only the way back, and in the middle what there is instead of an editor.
private struct ClosedPage<Content: View>: View {
    let onClose: () -> Void
    @ViewBuilder let content: Content

    var body: some View {
        content
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .safeAreaInset(edge: .top, alignment: .leading) {
                IconAction(icon: .lucideX, name: .editClose, action: onClose).padding(.horizontal, EditBar.margin)
            }
    }
}

private struct Absence: View {
    let text: Text
    let onRetry: () -> Void

    var body: some View {
        VStack(spacing: 12) {
            text.type(.bodyLarge).foregroundStyle(Palette.text).multilineTextAlignment(.center)
            QuietButton(title: .retry, action: onRetry)
        }
        .padding(32)
    }
}

/// A photo whose edit this app would not show right: as the server draws it, why, and how to get back to the original.
private struct LockedPage: View {
    let photo: Photo
    let session: Session
    let lock: EditLock
    let onRetry: () -> Void
    let onClose: () -> Void
    @State private var picture: LoadedPicture?
    @State private var isAsking = false

    var body: some View {
        ClosedPage(onClose: onClose) {
            VStack(spacing: 16) {
                ZStack {
                    if let picture {
                        Image(uiImage: picture.image).resizable().scaledToFit().accessibilityLabel(Text(.editPhoto))
                    } else {
                        ProgressView()
                    }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                VStack(spacing: 4) {
                    Text(text)
                        .type(.bodyMedium)
                        .foregroundStyle(Palette.text)
                        .multilineTextAlignment(.center)
                        .fixedSize(horizontal: false, vertical: true)
                    if lock.mayPass { QuietButton(title: .retry, action: onRetry) }
                    QuietButton(title: .editReset) { isAsking = true }
                }
                .padding(.horizontal, 24)
                .padding(.bottom, 12)
                .readableWidth()
            }
        }
        .resetQuestion(isPresented: $isAsking, photo: photo, session: session, onDone: onClose)
        .task {
            guard let pictures = try? session.pictures else { return }
            picture = await pictures.kept(photo.key, .screen)
            if picture?.isCurrent(for: photo.version) != true, let fetched = await pictures.fetched(photo.key, .screen) {
                picture = fetched
            }
        }
    }

    private var text: LocalizedStringResource {
        switch lock {
        case .later: .editLockedLater
        case .notYet: .editLockedNotYet
        case .lookAway: .editLockedLookAway
        case .lightAway: .editLockedLightAway
        case .mapAway: .editLockedMapAway
        case .mapGone: .editLockedMapGone
        }
    }
}

extension EditLock {
    /// Whether it may be gone the next time.
    var mayPass: Bool {
        switch self {
        case .later, .notYet, .mapGone: false
        case .lookAway, .lightAway, .mapAway: true
        }
    }
}

extension View {
    /// Asks before all of the edit of a photo goes, also of one that does not open here.
    func resetQuestion(isPresented: Binding<Bool>, photo: Photo, session: Session, onDone: @escaping () -> Void = {}) -> some View {
        alert(Text(.editResetTitle), isPresented: isPresented) {
            Button(role: .destructive) {
                Task {
                    do throws(Problem) {
                        try await session.resetEdits(of: [photo.key])
                        onDone()
                    } catch {
                        session.notices.tell(error.message)
                    }
                }
            } label: {
                Text(.editReset)
            }
            Button(role: .cancel) {
            } label: {
                Text(.cancel)
            }
        } message: {
            Text(.editResetText)
        }
    }
}

import EleaEngine
import SwiftUI

/// The people a photo shows, for opening, naming and correcting, and for answering the guesses of the server.
struct PeopleInPhoto: View {
    /// A photo of a crowd has more faces than anybody wants to name; those nobody knows wait behind a button.
    private static let unknownShown = 3

    let faces: OpenFaces
    let isShared: Bool
    let dealings: PeopleDealings
    let onShow: (String) -> Void
    /// Shows where a face is.
    let onPoint: (PhotoFace) -> Void
    /// Has the user frame somebody to add or, with their face, anew; nil where that cannot be done.
    let onFrame: ((PhotoFace?) -> Void)?

    @State private var showsAll = false

    var body: some View {
        let sorted = SortedFaces(faces.all)
        if faces.found != nil, !sorted.isEmpty || onFrame != nil {
            let unknown = showsAll ? sorted.unknown : Array(sorted.unknown.prefix(Self.unknownShown))
            VStack(alignment: .leading, spacing: 8) {
                HStack(spacing: 8) {
                    Text(.people)
                        .type(.titleMedium)
                        .foregroundStyle(Palette.text)
                        .accessibilityAddTraits(.isHeader)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    if let onFrame { IconAction(icon: .lucidePlus, name: .faceAdd) { onFrame(nil) } }
                }
                .padding(.horizontal, Metrics.titleMargin - Metrics.pageMargin)
                if sorted.isEmpty {
                    SheetText(.infoPeopleNone)
                } else {
                    Segments {
                        ForEach(sorted.known + unknown + sorted.away) { row(for: $0) }
                    }
                }
                let more = sorted.unknown.count - unknown.count
                if more > 0 { QuietButton(title: .facesMore(more)) { showsAll = true } }
            }
        }
    }

    private func row(for face: PhotoFace) -> some View {
        HStack(spacing: 0) {
            Button {
                if let person = face.face.person { onShow(person) } else { dealings.ask(whoIs: face, isShared: isShared) }
            } label: {
                HStack(spacing: 14) {
                    FaceImage(face: face.id, session: dealings.session, frame: face.face.frame).frame(width: 44)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(verbatim: face.title).type(.titleMedium).foregroundStyle(Palette.text).lineLimit(2)
                        if face.face.frame == nil {
                            Text(.faceCutAway).type(.bodySmall).foregroundStyle(Palette.secondaryText)
                        }
                    }
                    .multilineTextAlignment(.leading)
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .padding(.leading, 16)
                .padding(.vertical, 10)
                .contentShape(.rect)
            }
            .buttonStyle(PressedRowStyle())
            .accessibilityElement(children: .combine)
            if let guess = face.guess {
                IconAction(icon: .lucideCheck, name: .faceYes(guess.name)) { dealings.confirm(guess) }
                IconAction(icon: .lucideX, name: .personNotNamed(guess.name)) { dealings.deny(guess) }
            } else if !face.isNamed {
                QuietButton(title: .personAddName) { dealings.ask(whoIs: face, isShared: isShared) }
            }
            IconMenu(icon: .lucideEllipsisVertical, name: .personActions(face.name)) {
                let isSeen = face.face.frame != nil
                FaceMenu(
                    face: face,
                    isShared: isShared,
                    dealings: dealings,
                    onShow: onShow,
                    onPoint: isSeen ? { onPoint(face) } : nil,
                    onMove: isSeen ? onFrame.map { onFrame in { onFrame(face) } } : nil
                )
            }
        }
        .padding(.trailing, 4)
        .frame(minHeight: 60)
    }
}

private extension PhotoFace {
    /// What to call them, or else the question who they are.
    var title: String { guess.map { String(localized: .peopleIsThis($0.name)) } ?? name }

    var name: String {
        if isNamed { return face.name }
        return guess?.name ?? String(localized: face.person == nil ? .faceUnknown : .personUnnamed)
    }
}

/// The photos of a person over what led to them.
struct PersonSheet: View {
    let id: String
    let session: Session
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        GeometryReader { window in
            let floatingOffset = window.safeAreaInsets.floatingOffset
            NavigationStack {
                PersonScreen(id: id, session: session)
                    .toolbar {
                        ToolbarItem(placement: .topBarLeading) { BarAction(icon: .lucideX, name: .close) { dismiss() } }
                    }
            }
            .environment(\.floatingOffset, floatingOffset)
            .overlay(alignment: .bottom) {
                NoticePill(notices: session.notices).padding(.bottom, floatingOffset + FloatingBar.height + 12)
            }
        }
        .ignoresSafeArea(.keyboard)
        .presentationDragIndicator(.visible)
    }
}

extension View {
    /// Opens the photos of the person with the id `shown` names.
    func personSheet(_ shown: Binding<String?>, session: Session) -> some View {
        sheet(
            isPresented: Binding {
                shown.wrappedValue != nil
            } set: {
                if !$0 { shown.wrappedValue = nil }
            }
        ) {
            if let id = shown.wrappedValue { PersonSheet(id: id, session: session) }
        }
    }
}

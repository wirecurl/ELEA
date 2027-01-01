import EleaEngine
import SwiftUI

/// The photos and videos that show a person.
struct PersonScreen: View {
    /// Who it was opened for. They may become somebody else here.
    let first: String
    let session: Session

    @State private var open: OpenPerson?
    @State private var loader: PictureLoader?
    @State private var dealings: PeopleDealings
    @State private var selection = Selection()
    @State private var isHeaderGone = false
    @Environment(\.statusBarHeight) private var statusBarHeight

    init(id: String, session: Session) {
        first = id
        self.session = session
        _dealings = State(initialValue: PeopleDealings(session: session))
    }

    private var people: PeopleState { session.people.state }
    private var id: String { people.now(first) }
    private var person: Person? { people[id] }

    var body: some View {
        GeometryReader { page in
            content(under: page.safeAreaInsets.top - statusBarHeight)
        }
        .background(Palette.page)
        .pageTitle(Text(verbatim: person?.label ?? ""), isShown: isHeaderGone)
        // The grid shades what is under it itself.
        .toolbarBackgroundVisibility(.hidden, for: .navigationBar)
        .toolbar {
            if let person, !selection.isActive {
                ToolbarItem(placement: .topBarTrailing) {
                    BarMenu(icon: .lucideEllipsisVertical, name: .personActions(person.label)) {
                        if open?.timeline?.isEmpty == false {
                            MenuAction(icon: .lucideCircleCheck, name: .select) { selection.begin() }
                            Divider()
                        }
                        PersonActions(person: person, dealings: dealings)
                    }
                }
            }
        }
        .selectionBar(selection, of: open, session: session)
        .peopleQuestions(dealings)
        .task(id: id) {
            await session.people.want()
            guard let pictures = try? session.pictures else { return }
            if loader == nil { loader = PictureLoader(source: pictures) }
            // It is asked again whenever something that covered the page is gone.
            guard open?.id != id else { return }
            isHeaderGone = false
            open = try? session.people.open(id)
        }
        .onChange(of: session.library.isRefreshing) { _, isRefreshing in if !isRefreshing { loader?.retry() } }
    }

    @ViewBuilder
    private func content(under bar: CGFloat) -> some View {
        if let person, let open, let loader, let timeline = open.timeline, !timeline.isEmpty {
            PhotoGrid(
                timeline: timeline,
                loader: loader,
                selection: selection,
                returns: 0,
                bars: PhotoGridBars(top: bar),
                isHeaderGone: $isHeaderGone,
                onOpen: { key, grid in grid.open(key, of: open, session: session) },
                onRefresh: session.refresh
            ) {
                PersonHeader(person: person, dealings: dealings)
            }
            .ignoresSafeArea()
        } else {
            ScrollView {
                VStack(spacing: 24) {
                    if let person {
                        PersonHeader(person: person, dealings: dealings)
                        if open?.timeline != nil {
                            EmptyState(icon: .lucideImages, title: .personEmptyTitle, text: .personEmptyText).padding(.top, 48)
                        }
                    } else if people.all != nil {
                        EmptyState(icon: .lucideUserX, title: .personGoneTitle, text: .personGoneText).padding(.top, 48)
                    }
                }
                .readableWidth()
            }
            .refreshable { session.refresh() }
        }
    }
}

private struct PersonHeader: View {
    let person: Person
    let dealings: PeopleDealings

    var body: some View {
        HStack(spacing: 16) {
            FaceImage(face: person.face, session: dealings.session).frame(width: 72)
            VStack(alignment: .leading, spacing: 4) {
                LargeTitle(text: Text(verbatim: person.label))
                Text(verbatim: facts.joined(separator: " · ")).type(.bodyMedium).foregroundStyle(Palette.secondaryText)
                if person.name.isEmpty {
                    Button {
                        dealings.ask(.name(person))
                    } label: {
                        Text(.personAddName).type(.labelLarge).foregroundStyle(Palette.accent).frame(minHeight: 44).contentShape(.rect)
                    }
                    .buttonStyle(.plain)
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, Metrics.titleMargin)
        .padding(.top, 12)
        .padding(.bottom, 4)
    }

    private var facts: [String] {
        var facts = [String(localized: .photoCount(Int(person.count)))]
        if person.isShared { facts.append(String(localized: .sharedLibrary)) }
        if person.isHidden { facts.append(String(localized: .peopleHidden)) }
        return facts
    }
}

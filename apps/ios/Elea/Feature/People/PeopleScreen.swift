import EleaEngine
import SwiftUI

/// The people in the photos and videos, those with a name first.
struct PeopleScreen: View {
    let session: Session
    let onOpen: (String) -> Void
    let onReview: () -> Void

    @State private var dealings: PeopleDealings
    @State private var showsHidden = false

    init(session: Session, onOpen: @escaping (String) -> Void, onReview: @escaping () -> Void) {
        self.session = session
        self.onOpen = onOpen
        self.onReview = onReview
        _dealings = State(initialValue: PeopleDealings(session: session))
    }

    private var state: PeopleState { session.people.state }

    var body: some View {
        CardPage(title: Text(.people)) {
            LibraryProblem(library: session.library)
            if let people = state.all {
                if people.isEmpty { absence } else { content(PeopleGroups(people)) }
            }
        }
        .refreshable { session.refresh() }
        .toolbar {
            if state.all?.contains(where: \.isHidden) == true {
                ToolbarItem(placement: .topBarTrailing) {
                    BarAction(
                        icon: showsHidden ? .lucideEye : .lucideEyeOff,
                        name: showsHidden ? .peopleConcealHidden : .peopleShowHidden
                    ) {
                        showsHidden.toggle()
                    }
                }
            }
        }
        .peopleQuestions(dealings)
        .task { await session.people.want() }
        // Whatever changes the people, here or on the server, can answer a question or raise one.
        .task(id: Occasion(people: state.all, isRefreshing: session.library.isRefreshing)) {
            if !session.library.isRefreshing { await session.people.ask() }
        }
    }

    @ViewBuilder
    private func content(_ groups: PeopleGroups) -> some View {
        if let questions = state.status?.questions, questions > 0 {
            Segments {
                LinkRow(
                    icon: .lucideSparkles,
                    title: Text(.peopleReview(Int(questions))),
                    detail: Text(.peopleReviewTitle),
                    action: onReview
                )
            }
        }
        group(.peopleNamed, of: groups.named)
        group(.peopleUnnamed, text: .peopleUnnamedText, of: groups.unnamed)
        if showsHidden {
            group(.peopleHidden, of: groups.hidden)
        } else if groups.named.isEmpty, groups.unnamed.isEmpty {
            SheetText(.peopleAllHidden)
        }
    }

    @ViewBuilder
    private func group(_ title: LocalizedStringResource, text: LocalizedStringResource? = nil, of people: [Person]) -> some View {
        if !people.isEmpty {
            VStack(alignment: .leading, spacing: 12) {
                VStack(alignment: .leading, spacing: 4) {
                    Text(title).type(.titleLarge).foregroundStyle(Palette.text).accessibilityAddTraits(.isHeader)
                    if let text { Text(text).type(.bodyMedium).foregroundStyle(Palette.secondaryText) }
                }
                .padding(.horizontal, Metrics.titleMargin - Metrics.pageMargin)
                PeopleGrid(people: people, dealings: dealings, onOpen: onOpen)
            }
        }
    }

    /// In place of people where there are none.
    @ViewBuilder
    private var absence: some View {
        Group {
            if state.status?.isOn == false {
                EmptyState(icon: .lucideUserX, title: .peopleOffTitle, text: .peopleOffText)
            } else if state.status != nil, session.library.isComplete {
                EmptyState(icon: .lucideUserRoundSearch, title: .peopleEmptyTitle, text: .peopleEmptyText)
            } else if session.library.problem == nil {
                EmptyState(icon: .lucideUserRoundSearch, title: .peopleLoadingTitle, text: .peopleLoadingText)
            }
        }
        .padding(.top, 48)
        .frame(maxWidth: .infinity)
    }
}

/// When the server is asked anew what it is not sure about.
private struct Occasion: Equatable {
    let people: [Person]?
    let isRefreshing: Bool
}

private struct PeopleGrid: View {
    let people: [Person]
    let dealings: PeopleDealings
    let onOpen: (String) -> Void
    /// Large letters need wider tiles, or they break names apart.
    @ScaledMetric(relativeTo: .subheadline) private var tile: CGFloat = 100

    var body: some View {
        LazyVGrid(columns: [GridItem(.adaptive(minimum: min(tile, 160)), spacing: 12, alignment: .top)], spacing: 16) {
            ForEach(people, id: \.id) { person in
                Button {
                    onOpen(person.id)
                } label: {
                    PersonTile(person: person, session: dealings.session)
                }
                .buttonStyle(PressedTileStyle())
                .contextMenu { PersonActions(person: person, dealings: dealings) }
                .tint(Palette.text)
            }
        }
        .padding(.horizontal, Metrics.titleMargin - Metrics.pageMargin)
    }
}

private struct PersonTile: View {
    let person: Person
    let session: Session

    var body: some View {
        VStack(spacing: 2) {
            FaceImage(face: person.face, session: session).padding(.bottom, 6)
            if person.name.isEmpty {
                // The heading above them says that they have no name, but only to those who see it.
                count.accessibilityLabel(Text(verbatim: "\(person.label), \(String(localized: .photoCount(Int(person.count))))"))
            } else {
                Text(verbatim: person.name).type(.labelLarge).foregroundStyle(Palette.text).lineLimit(2)
                count
            }
        }
        .multilineTextAlignment(.center)
        .frame(maxWidth: .infinity)
        .contentShape(.rect)
        .accessibilityElement(children: .combine)
    }

    private var count: some View {
        HStack(spacing: 4) {
            if person.isShared { Lucide(.lucideUsers, size: 12).accessibilityLabel(Text(.sharedLibrary)) }
            Text(.photoCount(Int(person.count)))
        }
        .type(.bodySmall)
        .foregroundStyle(Palette.secondaryText)
    }
}

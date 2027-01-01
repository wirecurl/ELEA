import EleaEngine
import SwiftUI

/// Who may be whom, for the user to answer.
struct PeopleReviewScreen: View {
    let session: Session
    let onOpen: (String) -> Void

    @State private var review: PeopleReview
    @State private var dealings: PeopleDealings

    init(session: Session, onOpen: @escaping (String) -> Void) {
        self.session = session
        self.onOpen = onOpen
        _review = State(initialValue: PeopleReview(session: session))
        _dealings = State(initialValue: PeopleDealings(session: session))
    }

    var body: some View {
        CardPage(title: Text(.peopleReviewTitle)) {
            if let questions = review.questions, !questions.alike.isEmpty || !questions.faces.isEmpty {
                SheetText(.peopleReviewText)
                ForEach(questions.alike, id: \.self) { pair in
                    QuestionCard { AlikeQuestion(pair: pair, dealings: dealings, onOpen: onOpen) { review.answered(pair) } }
                }
                ForEach(questions.faces, id: \.person.id) { asked in
                    QuestionCard { FacesQuestion(asked: asked, dealings: dealings, onOpen: onOpen, onAnswer: review.answered) }
                }
            } else {
                absence.padding(.top, 48).frame(maxWidth: .infinity)
            }
        }
        .refreshable {
            session.refresh()
            await review.load()
        }
        .peopleQuestions(dealings)
        .task { await session.people.want() }
        // Every answer, here or elsewhere, may settle a question or raise another once the server has it.
        .task(id: session.library.isRefreshing) { if !session.library.isRefreshing { await review.load() } }
        .onChange(of: session.people.state.all) { Task { await review.load() } }
    }

    @ViewBuilder
    private var absence: some View {
        if let problem = review.problem {
            VStack(spacing: 0) {
                let isAway = problem == .Unreachable || problem == .UnreachableNearby
                EmptyState(icon: .lucideCloudOff, title: .peopleReviewFailedTitle, text: isAway ? .peopleOfflineText : .problemOther)
                QuietButton(title: .retry) { Task { await review.load() } }
            }
        } else if review.questions == nil {
            ProgressView().padding(.top, 24)
        } else {
            EmptyState(icon: .lucideCircleCheck, title: .peopleReviewedTitle, text: .peopleReviewedText)
        }
    }
}

private struct QuestionCard<Content: View>: View {
    @ViewBuilder let content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 16) { content }
            .padding(16)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Palette.card, in: .rect(cornerRadius: SegmentShape.outer, style: .continuous))
    }
}

/// Two people who may be one.
private struct AlikeQuestion: View {
    let pair: AlikePeople
    let dealings: PeopleDealings
    let onOpen: (String) -> Void
    let onAnswer: () -> Void

    var body: some View {
        let (kept, other) = pair.keptFirst
        let session = dealings.session
        Text(.peopleAlikeTitle).type(.titleLarge).foregroundStyle(Palette.text).accessibilityAddTraits(.isHeader)
        HStack(alignment: .top, spacing: 16) {
            ForEach([kept, other], id: \.id) { person in
                Button {
                    onOpen(person.id)
                } label: {
                    VStack(spacing: 2) {
                        FaceImage(face: person.face, session: session).frame(maxWidth: 96).padding(.bottom, 6)
                        Text(verbatim: person.label).type(.labelLarge).foregroundStyle(Palette.text).lineLimit(2)
                        Text(.photoCount(Int(person.count))).type(.bodySmall).foregroundStyle(Palette.secondaryText)
                    }
                    .multilineTextAlignment(.center)
                    .frame(maxWidth: .infinity)
                    .contentShape(.rect)
                }
                .buttonStyle(PressedTileStyle())
                .accessibilityElement(children: .combine)
            }
        }
        Answers(yes: Text(.peopleAlikeYes), no: Text(.peopleAlikeNo)) {
            onAnswer()
            dealings.act { () throws(Problem) in try await session.merge(other, into: kept) }
        } onNo: {
            onAnswer()
            dealings.act { () throws(Problem) in try await session.keepApart(kept, other) }
        }
    }
}

/// Faces that may be a person's. The answer is for those picked, or for all shown while none is; the others wait for an
/// answer of their own.
private struct FacesQuestion: View {
    let asked: SuggestedFaces
    let dealings: PeopleDealings
    let onOpen: (String) -> Void
    let onAnswer: (Set<String>) -> Void

    @State private var picked: Set<String> = []

    var body: some View {
        let person = asked.person
        let session = dealings.session
        // Faces answered elsewhere meanwhile are gone from the list, and from the answer.
        let chosen = asked.faces.filter(picked.contains)
        let faces = chosen.isEmpty ? asked.faces : chosen
        Button {
            onOpen(person.id)
        } label: {
            HStack(spacing: 16) {
                FaceImage(face: person.face, session: session).frame(width: 56)
                VStack(alignment: .leading, spacing: 2) {
                    Text(.peopleIsThis(person.label)).type(.titleLarge).foregroundStyle(Palette.text)
                    Text(.peopleSuggestedCount(Int(asked.count))).type(.bodyMedium).foregroundStyle(Palette.secondaryText)
                }
                .multilineTextAlignment(.leading)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .contentShape(.rect)
        }
        .buttonStyle(PressedTileStyle())
        .accessibilityElement(children: .combine)
        LazyVGrid(columns: [GridItem(.adaptive(minimum: 68), spacing: 8)], spacing: 8) {
            ForEach(Array(asked.faces.enumerated()), id: \.element) { index, face in
                let isPicked = picked.contains(face)
                Button {
                    if isPicked { picked.remove(face) } else { picked.insert(face) }
                } label: {
                    FaceImage(face: face, session: session).faceRing(isPicked)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(Text(.faceNumber(index + 1)))
                .accessibilityAddTraits(isPicked ? .isSelected : [])
            }
        }
        .sensoryFeedback(.selection, trigger: picked)
        let count = faces.count
        Answers(
            yes: Text(chosen.isEmpty ? .peopleYesAll(count) : .peopleYesSome(count)),
            no: Text(chosen.isEmpty ? .peopleNoAll(count) : .peopleNoSome(count))
        ) {
            onAnswer(Set(faces))
            dealings.act { () throws(Problem) in
                let done = String(localized: .peopleFacesConfirmed(count, person.label))
                try await session.assign(.these(ids: faces), to: .known(person: person.id), done: done)
            }
        } onNo: {
            onAnswer(Set(faces))
            dealings.act { () throws(Problem) in
                let done = String(localized: .peopleFacesRefused(count, person.label))
                try await session.reject(.these(ids: faces), of: person.id, done: done)
            }
        }
    }
}

/// The two answers to a question, beside each other where there is room.
private struct Answers: View {
    let yes: Text
    let no: Text
    let onYes: () -> Void
    let onNo: () -> Void

    var body: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 8) { buttons }
            VStack(alignment: .leading, spacing: 8) { buttons }
        }
    }

    @ViewBuilder
    private var buttons: some View {
        Button(action: onYes) { yes.type(.labelLarge).fixedSize() }.buttonStyle(AnswerStyle(isFilled: true))
        Button(action: onNo) { no.type(.labelLarge).fixedSize() }.buttonStyle(AnswerStyle(isFilled: false))
    }
}

private struct AnswerStyle: ButtonStyle {
    let isFilled: Bool

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .foregroundStyle(isFilled ? Palette.onAccent : Palette.accent)
            .padding(.horizontal, 18)
            .frame(minHeight: 44)
            .background(isFilled ? Palette.accent : .clear, in: .capsule)
            .contentShape(.capsule)
            .opacity(configuration.isPressed ? 0.75 : 1)
    }
}

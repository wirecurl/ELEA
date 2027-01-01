import EleaEngine
import SwiftUI

/// Asks who somebody is: one of the people of the same library, or with `onName` somebody new by their name.
/// A name somebody has already leads to the question whether it is them, so that nobody becomes one with another by
/// accident; with `merges`, where two become one, so does choosing somebody.
struct WhoSheet: View {
    let session: Session
    let title: LocalizedStringResource
    var text: Text?
    /// The people of both libraries never mix.
    let isShared: Bool
    /// Who it is not, by their id.
    var except: String?
    var face: String?
    /// The name to change.
    var initial = ""
    var merges = false
    let onPerson: (Person) -> Void
    var onName: ((String) -> Void)?

    @State private var people: [Person]?
    @State private var typed = ""
    /// Who the answer may mean, once the user has to say.
    @State private var meant: [Person] = []
    @State private var problem: Problem?
    @FocusState private var isTyping: Bool

    private var name: String { typed.trimmingCharacters(in: .whitespacesAndNewlines) }

    var body: some View {
        Group {
            if meant.isEmpty {
                question
            } else {
                let isSameName = meant[0].name.isSameName(as: name)
                SameSheet(
                    people: meant,
                    session: session,
                    onSame: onPerson,
                    onOther: isSameName ? onName.map { onName in { onName(name) } } : nil
                ) {
                    meant = []
                }
            }
        }
        .task {
            if typed.isEmpty { typed = initial }
            // Without a name yet, the people to choose from come before the keyboard.
            isTyping = !typed.isEmpty
            do throws(Problem) {
                let people = try await session.namedPeople(in: isShared ? .shared : .personal)
                self.people = people.filter { $0.id != except }
            } catch {
                problem = error
            }
        }
    }

    private var question: some View {
        SheetPage(title: title) {
            if let text { SheetText(text) }
            HStack(spacing: 16) {
                if let face { FaceImage(face: face, session: session).frame(width: 56) }
                TextField(text: $typed) {
                    Text(onName == nil ? .personFind : .personNameOrPerson).foregroundStyle(Palette.secondaryText)
                }
                .textFieldStyle(.plain)
                .type(.bodyLarge)
                .foregroundStyle(Palette.text)
                .textContentType(.name)
                .textInputAutocapitalization(.words)
                .autocorrectionDisabled()
                .submitLabel(.done)
                .focused($isTyping)
                .onSubmit(submit)
                .padding(.horizontal, 16)
                .frame(minHeight: 52)
                .background(Palette.card, in: .rect(cornerRadius: 16, style: .continuous))
            }
            if let people {
                let matching = people.filter { typed == initial || typed.isFound(in: $0.name) }
                LazySegments(items: matching, id: \.id) { person in
                    PersonRow(person: person, session: session) { if merges { meant = [person] } else { onPerson(person) } }
                }
                if matching.isEmpty, onName == nil { SheetText(people.isEmpty ? .personNobodyElse : .personNoneFound) }
            }
            if let problem { ProblemText(problem.message) }
        } footer: {
            if onName != nil { ActionButton(title: .personSave, action: submit).disabled(name.isEmpty || people == nil) }
        }
    }

    private func submit() {
        guard let onName, let people, !name.isEmpty else { return }
        let alike = people.filter { $0.name.isSameName(as: name) }
        if alike.isEmpty { onName(name) } else { meant = alike }
    }
}

/// Somebody to choose.
private struct PersonRow: View {
    let person: Person
    let session: Session
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 14) {
                FaceImage(face: person.face, session: session).frame(width: 44)
                PersonText(person: person)
            }
            .cardRow()
        }
        .buttonStyle(PressedRowStyle())
        .accessibilityElement(children: .combine)
    }
}

private struct PersonText: View {
    let person: Person

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(verbatim: person.label).type(.titleMedium).foregroundStyle(Palette.text).lineLimit(2)
            Text(.photoCount(Int(person.count))).type(.bodySmall).foregroundStyle(Palette.secondaryText)
        }
        .multilineTextAlignment(.leading)
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// Asks whether one of these is meant, or with `onOther` somebody else who only has the same name.
private struct SameSheet: View {
    let people: [Person]
    let session: Session
    let onSame: (Person) -> Void
    let onOther: (() -> Void)?
    let onBack: () -> Void

    @State private var chosen: String?

    var body: some View {
        SheetPage(title: .personSameTitle(people[0].label)) {
            SheetText(.personSameText)
            Segments {
                ForEach(people, id: \.id) { person in
                    if people.count == 1 {
                        HStack(spacing: 14) {
                            FaceImage(face: person.face, session: session).frame(width: 56)
                            PersonText(person: person)
                        }
                        .cardRow()
                        .accessibilityElement(children: .combine)
                    } else {
                        let count = Text(.photoCount(Int(person.count)))
                        CheckRow(title: Text(verbatim: person.label), detail: count, isChosen: chosen == person.id) {
                            chosen = person.id
                        } picture: {
                            FaceImage(face: person.face, session: session).frame(width: 56)
                        }
                    }
                }
            }
        } footer: {
            let same = people.count == 1 ? people[0] : people.first { $0.id == chosen }
            ActionButton(title: .personSameYes) { if let same { onSame(same) } }.disabled(same == nil)
            if let onOther { QuietButton(title: .personSameNo, action: onOther) }
            QuietButton(title: .back, action: onBack)
        }
    }
}

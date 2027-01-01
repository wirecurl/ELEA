import EleaEngine
import SwiftUI

/// Asks who has to be in the photos, all at once.
struct PeopleSheet: View {
    let session: Session
    let library: LibraryPart
    /// Whether it says of whom is of the shared library that they are.
    let tellsShared: Bool
    let onChoose: ([Person]) -> Void

    @State private var chosen: [Person]
    @State private var people: [Person]?
    @State private var sought = ""
    @State private var problem: Problem?
    @Environment(\.dismiss) private var dismiss

    init(session: Session, library: LibraryPart, tellsShared: Bool, chosen: [Person], onChoose: @escaping ([Person]) -> Void) {
        self.session = session
        self.library = library
        self.tellsShared = tellsShared
        self.onChoose = onChoose
        _chosen = State(initialValue: chosen)
    }

    var body: some View {
        SheetPage(title: .searchPeopleTitle) {
            if let people {
                let askable = people.askable(beside: chosen)
                SheetText(askable.isEmpty ? .searchPeopleNone : isFull ? .searchPeopleMost(SearchFilters.mostPeople) : .searchPeopleText)
                ChoiceField(label: .searchPeopleFind, count: askable.count, text: $sought)
                let matching = askable.filter { sought.isFound(in: $0.name) }
                LazySegments(items: matching, id: \.id) { person in
                    let isChosen = chosen.contains { $0.id == person.id }
                    CheckRow(title: Text(verbatim: person.name), detail: detail(of: person), isChosen: isChosen) {
                        if isChosen { chosen.removeAll { $0.id == person.id } } else { chosen.append(person) }
                    } picture: {
                        FaceImage(face: person.face, session: session).frame(width: 44)
                    }
                    .disabled(isFull && !isChosen)
                }
                if matching.isEmpty, !askable.isEmpty { SheetText(.searchPeopleNotFound) }
            }
            if let problem { ProblemText(problem.message) }
        } footer: {
            ActionButton(title: .searchShow) {
                onChoose(chosen)
                dismiss()
            }
        }
        .task {
            do throws(Problem) {
                let people = try await session.namedPeople(in: library)
                // One who is gone could not be taken out.
                chosen = chosen.compactMap { one in people.first { $0.id == one.id } }
                self.people = people
            } catch {
                problem = error
            }
        }
    }

    private var isFull: Bool { chosen.count >= SearchFilters.mostPeople }

    private func detail(of person: Person) -> Text {
        let count = String(localized: .photoCount(Int(person.count)))
        let parts = tellsShared && person.isShared ? [count, String(localized: .sharedLibrary)] : [count]
        return Text(verbatim: parts.joined(separator: " · "))
    }
}

extension [Person] {
    /// Once somebody is `chosen` only those of the same library, since no photo is in both. Of the hidden ones only who is
    /// chosen already, to be taken back.
    func askable(beside chosen: [Person]) -> [Person] {
        let isShared = chosen.first?.isShared
        return filter { person in
            (isShared == nil || person.isShared == isShared) && (!person.isHidden || chosen.contains { $0.id == person.id })
        }
    }
}

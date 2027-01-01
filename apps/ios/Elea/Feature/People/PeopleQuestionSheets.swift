import EleaEngine
import SwiftUI

extension View {
    /// Asks what `dealings` has to ask. `onPlaced` is told once photos or a frame were given to somebody.
    func peopleQuestions(_ dealings: PeopleDealings, onPlaced: @escaping () -> Void = {}) -> some View {
        modifier(PeopleQuestionSheets(dealings: dealings, onPlaced: onPlaced))
    }
}

private struct PeopleQuestionSheets: ViewModifier {
    @Bindable var dealings: PeopleDealings
    let onPlaced: () -> Void

    func body(content: Content) -> some View {
        content
            .sheet(item: $dealings.question) { sheet(for: $0) }
            .alert(Text(.notDone), isPresented: hasProblem, presenting: dealings.problem) { _ in
                Button {
                } label: {
                    Text(.ok)
                }
            } message: {
                Text(verbatim: $0.message)
            }
    }

    private var session: Session { dealings.session }

    @ViewBuilder
    private func sheet(for question: PeopleDealings.Question) -> some View {
        switch question {
        case .name(let person):
            WhoSheet(
                session: session,
                title: person.name.isEmpty ? .personNameTitle : .personRenameTitle,
                isShared: person.isShared,
                except: person.id,
                face: person.face,
                initial: person.name,
                merges: true,
                onPerson: { merge(person, into: $0) },
                onName: { name in
                    dealings.act { () throws(Problem) in
                        if name != person.name { try await session.rename(person, to: name) }
                    }
                }
            )
        case .merge(let person):
            WhoSheet(
                session: session,
                title: .personMergeTitle,
                text: Text(.personMergeText),
                isShared: person.isShared,
                except: person.id,
                face: person.face,
                merges: true,
                onPerson: { merge(person, into: $0) }
            )
        case .cover(let person):
            CoverSheet(person: person, session: session) { face in
                dealings.act { () throws(Problem) in try await session.setFace(of: person.id, to: face) }
            }
        case .instead(let person, let faces, let photos):
            WhoSheet(
                session: session,
                title: .personWhoTitle,
                text: Text(.personWhoText(photos)),
                isShared: person.isShared,
                except: person.id,
                onPerson: { give(faces, to: .known(person: $0.id), photos, called: $0.label) },
                onName: { give(faces, to: .new(name: $0), photos, called: $0) }
            )
        case .whose(let face, let isShared):
            WhoSheet(
                session: session,
                title: .personNameTitle,
                isShared: isShared,
                except: face.face.person,
                face: face.id,
                onPerson: { assign(face, to: .known(person: $0.id), done: .faceAssigned($0.label)) },
                onName: { assign(face, to: .new(name: $0), done: .personNamed($0)) }
            )
        case .framed(let face):
            WhoSheet(
                session: session,
                title: .personNameTitle,
                isShared: face.isShared,
                onPerson: { add(face, of: .known(person: $0.id)) },
                onName: { add(face, of: .new(name: $0)) }
            )
        }
    }

    private func merge(_ person: Person, into other: Person) {
        dealings.act { () throws(Problem) in try await session.merge(person, into: other) }
    }

    private func give(_ faces: Faces, to somebody: Somebody, _ photos: Int, called name: String) {
        dealings.act { () throws(Problem) in
            try await session.assign(faces, to: somebody, done: String(localized: .personPhotosMoved(photos, name)))
            onPlaced()
        }
    }

    private func assign(_ face: PhotoFace, to somebody: Somebody, done: LocalizedStringResource) {
        dealings.act { () throws(Problem) in
            try await session.assign(.these(ids: [face.id]), to: somebody, done: String(localized: done))
        }
    }

    private func add(_ face: NewFace, of somebody: Somebody) {
        dealings.act { () throws(Problem) in
            try await session.add(face, of: somebody)
            onPlaced()
        }
    }

    private var hasProblem: Binding<Bool> {
        Binding {
            dealings.problem != nil
        } set: {
            if !$0 { dealings.problem = nil }
        }
    }
}

/// Asks by which of their faces somebody is shown.
private struct CoverSheet: View {
    let person: Person
    let session: Session
    let onChoose: (String) -> Void

    @State private var faces: [String] = []
    @State private var problem: Problem?
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        SheetPage(title: .personCoverTitle) {
            SheetText(person.name.isEmpty ? .personCoverUnnamedText : .personCoverText(person.name))
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 80), spacing: 12)], spacing: 12) {
                ForEach(Array(faces.enumerated()), id: \.element) { index, face in
                    let isChosen = face == person.face
                    Button {
                        if isChosen { dismiss() } else { onChoose(face) }
                    } label: {
                        FaceImage(face: face, session: session).faceRing(isChosen)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(Text(.faceNumber(index + 1)))
                    .accessibilityAddTraits(isChosen ? .isSelected : [])
                }
            }
            .padding(.horizontal, Metrics.titleMargin - Metrics.pageMargin)
            if let problem { ProblemText(problem.message) }
        } footer: {
        }
        .task { do throws(Problem) { faces = try await session.faces(of: person.id) } catch { problem = error } }
    }
}

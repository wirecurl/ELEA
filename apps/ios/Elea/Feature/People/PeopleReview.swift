import EleaEngine
import Observation

/// What the server is not sure about. Those there are stay while it is asked again.
@Observable
final class PeopleReview {
    private(set) var questions: PeopleQuestions?
    /// Why there are none, if the server could not be asked.
    private(set) var problem: Problem?

    @ObservationIgnored private let session: Session

    init(session: Session) { self.session = session }

    func load() async {
        do throws(Problem) {
            questions = try await session.peopleQuestions()
            problem = nil
        } catch {
            problem = error
        }
    }

    /// Asks no more about these faces; the server may not be there to say so.
    func answered(_ faces: Set<String>) {
        guard let questions else { return }
        let left = questions.faces.compactMap { asked -> SuggestedFaces? in
            let open = asked.faces.filter { !faces.contains($0) }
            let count = asked.count - UInt32(asked.faces.count - open.count)
            return open.isEmpty ? nil : SuggestedFaces(person: asked.person, faces: open, count: count)
        }
        self.questions = PeopleQuestions(alike: questions.alike, faces: left)
    }

    /// The same about whether two people are one.
    func answered(_ pair: AlikePeople) {
        guard let questions else { return }
        self.questions = PeopleQuestions(alike: questions.alike.filter { $0 != pair }, faces: questions.faces)
    }
}

import EleaEngine
import Foundation
import Testing

@testable import Elea

@MainActor
struct PeopleTests {
    private func session(_ answers: FakeEngine.Answers) async -> (session: Session, engine: FakeEngine) {
        var answers = answers
        answers.account = FakeEngine.anna
        let engine = FakeEngine(answers)
        let session = Session(device: "") { engine.opened(for: $0) }
        await session.start()
        return (session, engine)
    }

    private func wait(until isTrue: () -> Bool) async throws {
        for _ in 0..<500 where !isTrue() { try await Task.sleep(for: .milliseconds(10)) }
        #expect(isTrue())
    }

    @Test func `reads the people once somebody wants them, and whenever they may have changed`() async throws {
        let (session, engine) = await session(.init(people: [.sample("ada")]))
        #expect(session.people.state.all == nil)
        await session.people.want()
        #expect(session.people.state["ada"] == .sample("ada"))
        engine.change { $0.people = [.sample("ben", name: "Ben")] }
        engine.tell(.libraryChanged)
        try await wait { session.people.state.all == [.sample("ben", name: "Ben")] }
    }

    @Test func `keeps what the server said of its recognition while it is away`() async {
        let (session, engine) = await session(.init())
        await session.people.ask()
        #expect(session.people.state.status?.isOn == true)
        engine.change { $0.problem = .Unreachable }
        await session.people.ask()
        #expect(session.people.state.status?.isOn == true)
    }

    @Test func `follows the photos of a person`() async throws {
        let (session, engine) = await session(.init(personPhotos: ["ada": [.sample(1)]]))
        let person = try session.people.open("ada")
        try await wait { person.timeline?.photos.count == 1 }
        #expect(person.person == "ada" && person.album == nil)
        engine.change { $0.personPhotos["ada"] = [] }
        engine.tell(.libraryChanged)
        try await wait { person.timeline?.isEmpty == true }
    }

    @Test func `groups people by whether they have a name`() {
        let unnamed = Person.sample("b", name: "")
        let hidden = Person.sample("c", isHidden: true)
        let groups = PeopleGroups([.sample("a"), unnamed, hidden])
        #expect(groups.named == [.sample("a")] && groups.unnamed == [unnamed] && groups.hidden == [hidden])
    }

    @Test func `keeps the one with a name, or else with more photos`() {
        let named = Person.sample("a", count: 1)
        let few = Person.sample("b", name: "", count: 2)
        let many = Person.sample("c", name: "", count: 9)
        #expect(AlikePeople(one: few, other: named).keptFirst == (named, few))
        #expect(AlikePeople(one: named, other: many).keptFirst == (named, many))
        #expect(AlikePeople(one: few, other: many).keptFirst == (many, few))
        #expect(AlikePeople(one: many, other: few).keptFirst == (many, few))
    }

    @Test(arguments: [("Zoë", " zoe ", true), ("Ada", "Ada", true), ("Ada", "Adam", false), ("", "Ada", false)])
    func `takes names for the same as a reader does`(one: String, other: String, isSame: Bool) {
        #expect(one.isSameName(as: other) == isSame)
    }

    @Test func `tells what was said about a person and takes it back`() async throws {
        let (session, engine) = await session(.init(people: [.sample("ada", name: "")]))
        try await session.rename(.sample("ada", name: ""), to: "Ada")
        #expect(engine.now.people[0].name == "Ada" && session.notices.current != nil)
        await session.notices.undo()
        #expect(engine.now.undone == ["ada is Ada"])
    }

    @Test func `follows somebody who became one with another, until that is undone`() async throws {
        let (ada, girl) = (Person.sample("ada"), Person.sample("girl", name: ""))
        let (session, engine) = await session(.init(people: [ada, girl]))
        let people = session.people.state
        try await session.merge(girl, into: ada)
        #expect(people.now("girl") == "ada" && people.now("ada") == "ada")
        await session.notices.undo()
        #expect(people.now("girl") == "girl")

        // The other way round than before, which must not lead in a circle.
        try await session.merge(girl, into: ada)
        try await session.merge(ada, into: girl)
        #expect(people.now("ada") == "girl" && people.now("girl") == "girl")

        engine.change { $0.problem = .PersonGone }
        await #expect(throws: Problem.PersonGone) { try await session.merge(girl, into: .sample("ben")) }
        #expect(people.now("girl") == "girl")
    }

    @Test func `goes back to somebody who is there again after becoming one with another`() async throws {
        let (ada, girl) = (Person.sample("ada"), Person.sample("girl", name: ""))
        let (session, engine) = await session(.init(people: [ada, girl]))
        let people = session.people.state
        await session.people.want()
        try await session.merge(girl, into: ada)
        #expect(people.all == [ada, girl] && people.now("girl") == "ada", "the list may be of before")
        engine.tell(.libraryChanged)
        try await wait { people.all == [ada] }
        #expect(people.now("girl") == "ada")

        engine.change { $0.people = [ada, girl] }
        engine.tell(.changeRefused(problem: .PersonGone))
        engine.tell(.libraryChanged)
        try await wait { people.all == [ada, girl] }
        #expect(people.now("girl") == "girl")
    }

    @Test func `means only the faces of the person in a photo that is looked at alone`() async throws {
        let faces = [Face.sample("a", person: "ada"), .sample("b", person: "ben"), .sample("c"), .sample("d", person: "ada")]
        let (session, _) = await session(.init(faces: [1: faces]))
        #expect(try await session.faces(of: "ada", in: 1) == .these(ids: ["a", "d"]))
    }

    @Test func `says why something was not done`() async throws {
        let (session, engine) = await session(.init(problem: .FacesGone))
        let dealings = PeopleDealings(session: session)
        dealings.ask(.name(.sample("ada")))
        dealings.remove(.these(ids: ["a"]), of: .sample("ada"), photos: 1)
        #expect(dealings.question == nil)
        try await wait { dealings.problem == .FacesGone }
        dealings.ask(.merge(.sample("ada")))
        #expect(dealings.problem == nil && engine.now.said.isEmpty)
    }

    @Test func `tells what the server refused`() async throws {
        let (session, engine) = await session(.init())
        engine.tell(.changeRefused(problem: .PersonGone))
        try await wait { session.notices.current?.text == Problem.PersonGone.message }
    }

    @Test func `asks no more about what was answered`() async throws {
        let (ada, ben, eve) = (Person.sample("ada"), Person.sample("ben"), Person.sample("eve"))
        let pair = AlikePeople(one: ada, other: ben)
        let questions = PeopleQuestions(
            alike: [pair, AlikePeople(one: ada, other: eve)],
            faces: [SuggestedFaces(person: ada, faces: ["a", "b"], count: 9), SuggestedFaces(person: ben, faces: ["c"], count: 1)]
        )
        let (session, engine) = await session(.init(questions: questions))
        let review = PeopleReview(session: session)
        review.answered(["a"])
        #expect(review.questions == nil, "nothing was asked yet")
        await review.load()
        review.answered(pair)
        review.answered(["a", "c"])
        #expect(review.questions?.alike.map(\.other) == [eve])
        #expect(review.questions?.faces == [SuggestedFaces(person: ada, faces: ["b"], count: 8)])

        // Those there are stay while the server is away.
        engine.change { $0.problem = .Unreachable }
        await review.load()
        #expect(review.questions?.faces.count == 1 && review.problem == .Unreachable)
    }
}

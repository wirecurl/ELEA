import CoreGraphics
import EleaEngine
import Foundation
import Testing

@testable import Elea

@MainActor
struct PersonChoiceTests {
    private let editor = FakeEditor()
    private let desk: EditDesk
    private let masking: Masking
    private let search: MaskSearch

    /// Somebody on the left and somebody on the right.
    init() throws {
        desk = EditDesk(editor, session: Session(device: "") { _ in throw Problem.Unreachable }, developer: try Developer(), side: 2)
        masking = Masking(desk)
        search = MaskSearch(desk, for: masking)
        editor.change { $0.persons = [Self.person("one", .left), Self.person("other", .right)] }
    }

    private static func person(_ map: String, _ side: PersonSide, limit: MaskLimit? = nil) -> PersonState {
        PersonState(map: map, limit: limit, side: side, middle: MaskPoint(x: 0.5, y: 0.5))
    }

    private func until(_ isSo: () -> Bool) async throws {
        for _ in 0..<300 where !isSo() { try await Task.sleep(for: .milliseconds(10)) }
        try #require(isSo())
    }

    private func choice(isAround: Bool = false, joining: MaskJoining? = nil) async throws -> PersonChoice {
        search.add(.person, isAround: isAround, joining: joining)
        try await until { search.choice != nil }
        return try #require(search.choice)
    }

    private func touches() -> EditTouches {
        let zoom = StageZoom(desk)
        zoom.size = CGSize(width: 400, height: 300)
        return EditTouches(
            desk: desk,
            tools: PhotoTools(desk),
            masking: masking,
            search: search,
            grip: masking.grip,
            zoom: zoom,
            onTurn: { _ in },
            motion: nil
        )
    }

    @Test func `who was found is to be chosen before there is a mask`() async throws {
        let choice = try await choice()
        #expect(choice.persons.map(\.letter) == ["A", "B"] && choice.told == .editPersonsLimit)
        #expect(search.wanted == nil && search.isOpen && masking.all.isEmpty && !desk.state.canUndo)
        search.choose(choice.persons[1])
        #expect(masking.mask?.kind == .person && masking.showsArea && !search.isOpen)

        let further = try await self.choice(isAround: true)
        #expect(editor.now.sought == [.person], "they are looked for once")
        search.choose(further.persons[0])
        #expect(masking.index == 1 && masking.mask?.kind == .aroundPerson)
    }

    @Test func `their places and pictures come as the photo lies`() async throws {
        let choice = try await choice()
        #expect(choice.areas.isEmpty && choice.pictures.isEmpty)
        await choice.follow()
        #expect(Set(choice.areas.keys) == ["one", "other"] && Set(choice.pictures.keys) == ["one", "other"])
        let before = choice.changes
        editor.change { $0.persons.reverse() }
        desk.cut { $0.mirror() }
        #expect(choice.changes != before)
        await choice.follow()
        #expect(choice.persons.map(\.id) == ["other", "one"] && choice.persons.map(\.letter) == ["A", "B"])
    }

    @Test(arguments: [
        (MaskLimit.subjects(most: 2), LocalizedStringResource.editPersonsFull),
        // The mask is of somebody already, and the photo may have room for others.
        (.otherSubject, .editSubjectOther),
    ])
    func `who cannot be chosen is left alone, and it says why`(_ limit: MaskLimit, _ told: LocalizedStringResource) async throws {
        editor.change { $0.persons = [Self.person("one", .left), Self.person("other", .right, limit: limit)] }
        let choice = try await choice()
        #expect(choice.told == told)
        search.choose(choice.persons[1])
        #expect(search.choice != nil && masking.all.isEmpty)
    }

    @Test func `giving it up takes back nothing else`() async throws {
        masking.add(.circle)
        _ = try await choice()
        #expect(search.drop() && search.choice == nil && !search.drop())
        #expect(masking.all.map(\.kind) == [.circle])
    }

    @Test func `leaving the masks gives up only persons`() async throws {
        _ = try await choice()
        search.dropPersons()
        #expect(!search.isOpen)
        editor.change { $0.known = [] }
        search.add(.person)
        search.dropPersons()
        #expect(!search.isOpen, "also while they are looked for")
        search.add(.sky)
        search.dropPersons()
        #expect(search.isOpen)
    }

    @Test func `a choice for a shape goes with the mask that it is for, and saving does not wait for it`() async throws {
        masking.add(.circle)
        masking.add(.gradient)
        search.add(.person, joining: .subtract)
        #expect(search.wanted != nil && !search.isAwaited)
        try await until { search.choice != nil }
        search.follow()
        #expect(search.choice != nil)
        masking.choose(0)
        search.follow()
        #expect(search.choice == nil)

        search.choose(try await choice(joining: .subtract).persons[0])
        #expect(masking.shapes.map(\.kind) == [.circle, .person] && masking.alone?.joining == .subtract)
    }

    @Test func `a photo of fewer than two says so`() async throws {
        editor.change { $0.findings = [.alone, .nothingClear] }
        for notice in [LocalizedStringResource.editPersonsOne, .editPersonsNone] {
            search.add(.person)
            try await until { search.notice != nil }
            #expect(search.notice?.told == notice && search.notice?.canPass == false && !search.isOpen)
        }
    }

    @Test func `a tap on the photo chooses who is there, and a finger does nothing else meanwhile`() async throws {
        desk.preview.stage = PixelSize(width: 400, height: 300)
        try await until { desk.preview.scene != nil }
        masking.add(.circle)
        let (choice, middle) = (try await choice(), CGPoint(x: 200, y: 150))
        #expect(touches().takesAll && touches().stroke(at: middle) == nil)
        #expect(touches().tap(at: middle) && search.choice === choice, "nobody is there")
        editor.change { $0.tapped = "other" }
        #expect(choice.at(middle) == choice.persons[1])
        #expect(touches().tap(at: CGPoint(x: -50, y: 150)) && search.choice === choice, "beside the photo")
        #expect(touches().tap(at: middle) && search.choice == nil && masking.mask?.kind == .person)
        #expect(!touches().takesAll && !touches().tap(at: middle) && touches().stroke(at: middle) != nil)
    }
}

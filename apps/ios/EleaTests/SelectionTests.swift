import EleaEngine
import Foundation
import Testing

@testable import Elea

@MainActor
struct SelectionTests {
    private func session(_ answers: FakeEngine.Answers = .init()) async -> (session: Session, engine: FakeEngine) {
        var answers = answers
        answers.account = FakeEngine.anna
        let engine = FakeEngine(answers)
        let session = Session(device: "") { engine.opened(for: $0) }
        await session.start()
        return (session, engine)
    }

    @Test func `picks photos and lets go of those that are gone`() {
        let selection = Selection()
        selection.begin()
        selection.keys = [2, 3]
        selection.keep(in: Timeline([.sample(1), .sample(3)]))
        #expect(selection.keys == [3] && selection.isActive)
        selection.end()
        #expect(selection.keys.isEmpty && !selection.isActive)
        selection.begin()
        #expect(selection.keys.isEmpty && selection.isActive)
    }

    @Test func `picks what a finger passes and takes it back when it returns`() {
        let timeline = Timeline((1...6).map { Photo.sample($0) })
        let order = timeline.photos.map(\.key)
        let on = Sweep(start: order[2], before: [order[0]])
        #expect(on.picked(to: order[2], in: timeline) == [order[0], order[2]])
        #expect(on.picked(to: order[4], in: timeline) == Set([order[0]] + order[2...4]))
        #expect(on.picked(to: order[3], in: timeline) == Set([order[0]] + order[2...3]))
        #expect(on.picked(to: order[1], in: timeline) == Set(order[0...2]))

        let off = Sweep(start: order[2], before: Set(order[1...3]))
        #expect(off.picked(to: order[5], in: timeline) == [order[1]], "begun on a picked one it lets go")
        #expect(off.picked(to: 99, in: timeline) == nil)
        #expect(Sweep(start: 99, before: []).picked(to: order[0], in: timeline) == nil)
    }

    @Test func `says what picked photos are together`() {
        var (stack, removable, only) = (
            Photo.sample(1, isFavorite: true), Photo.sample(2, isFavorite: true), Photo.sample(3, isAlbumOnly: true)
        )
        stack.stack = 4
        stack.isShared = true
        (stack.isRemovable, removable.isRemovable) = (true, true)
        only.isRemovable = false
        let timeline = Timeline([only, removable, stack])
        let two = Picked([1, 2, 9], in: timeline)
        #expect(two.keys == [2, 1], "in the order they are shown, without one that is gone")
        #expect(two.count == 5 && two.areFavorites && two.areRemovable && two.hasShared && !two.hasAlbumOnly)
        let all = Picked([1, 2, 3], in: timeline)
        #expect(!all.areFavorites && !all.areRemovable && all.hasAlbumOnly)
        #expect(Picked([], in: timeline).isEmpty)
    }

    @Test func `adds photos to albums and takes that back`() async throws {
        let (session, engine) = await session(.init(albumPhotos: ["a": [.sample(1)]]))
        let (a, b) = (Album.sample("a"), Album.sample("b", name: "Sea"))
        try await session.add([1, 2], to: [a, b])
        #expect(session.notices.current?.text == String(localized: .albumAddedSeveral(2)))
        await session.notices.undo()
        #expect(engine.now.undone == ["b 2", "a 1"], "the last one first")
        #expect(session.notices.current == nil)

        try await session.add([1], to: [a])
        #expect(session.notices.current?.text == String(localized: .albumThereAlready) && session.notices.current?.undo == nil)
        try await session.add([5], to: [b])
        #expect(session.notices.current?.text == String(localized: .albumAdded("Sea")))
        engine.change { $0.problem = .NotStored }
        await session.notices.undo()
        #expect(session.notices.current?.text == Problem.NotStored.message)
        await #expect(throws: Problem.NotStored) { try await session.add([6], to: [b]) }
    }

    @Test func `takes photos out of an album and takes that back`() async throws {
        let (session, engine) = await session(.init(albumPhotos: ["a": [.sample(1), .sample(2)]]))
        try await session.remove([1, 2, 3], from: "a")
        #expect(session.notices.current?.text == String(localized: .albumRemoved(2)))
        await session.notices.undo()
        #expect(engine.now.undone == ["a -2"])
        try await session.remove([1], from: "a")
        #expect(session.notices.current == nil, "nothing was there to take out")
    }

    @Test func `moves whole stacks to the trash`() async throws {
        let (session, engine) = await session(.init(stacked: [7, 8]))
        try await session.trash([1], stacksIn: .library)
        #expect(engine.now.trashed == [1, 7, 8])
    }

    @Test func `a notice goes by itself unless another comes`() async throws {
        let notices = Notices(time: .milliseconds(200))
        notices.tell("one")
        try await Task.sleep(for: .milliseconds(120))
        notices.tell("two")
        try await Task.sleep(for: .milliseconds(120))
        #expect(notices.current?.text == "two")
        for _ in 0..<200 where notices.current != nil { try await Task.sleep(for: .milliseconds(10)) }
        #expect(notices.current == nil)
    }

    @Test func `offers albums that take photos by what is sought`() {
        var smart = Album.sample("s")
        smart.isSmart = true
        #expect(!smart.takesPhotos && !Album.sample("v", role: .viewer).takesPhotos)
        #expect(Album.sample("c", role: .contributor).takesPhotos)
        let albums: [Album] = [.sample("a", name: "Café am See"), .sample("b", name: "Berge")]
        #expect(albums.matching(" cafe ").map(\.id) == ["a"])
        #expect(albums.matching(" ") == albums && albums.matching("x").isEmpty)
    }

    @Test func `has an album shown by the photo in the viewer or by the server's choice`() async throws {
        let (session, engine) = await session(.init(albums: [.sample("a")], albumPhotos: ["a": [.sample(1), .sample(2)]]))
        await session.albums.want()
        let open = try session.albums.open("a")
        for _ in 0..<500 where open.timeline == nil { try await Task.sleep(for: .milliseconds(10)) }
        let model = try #require(ViewerModel(key: 2, of: open, session: session))
        #expect(!model.isCover)
        await model.toggleCover()
        await session.albums.reread()
        #expect(engine.now.albums[0].cover == 2 && model.isCover)
        await model.toggleCover()
        #expect(engine.now.albums[0].cover == nil && !engine.now.albums[0].isCoverChosen)
        await model.removeFromAlbum()
        #expect(engine.now.albumPhotos["a"]?.map(\.key) == [1])
        engine.change { $0.problem = .NotStored }
        await model.removeFromAlbum()
        #expect(model.problem == .NotStored)
    }
}

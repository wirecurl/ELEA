import EleaEngine
import Foundation
import Testing

@testable import Elea

@MainActor
struct AlbumTests {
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

    @Test func `reads the albums only once somebody wants them`() async throws {
        let (session, engine) = await session(.init(albums: [.sample("a")]))
        engine.tell(.libraryChanged)
        try await wait { engine.now.readings == 2 }
        #expect(session.albums.state.all == nil && engine.now.albumReadings == 0)
        await session.albums.want()
        #expect(session.albums.state.all == [.sample("a")])
        engine.change { $0.albums = [] }
        engine.tell(.libraryChanged)
        try await wait { session.albums.state.all == [] }
        #expect(session.albums.state["a"] == nil)
    }

    @Test func `keeps an open album up to date until nobody holds it`() async throws {
        let (session, engine) = await session(.init(albumPhotos: ["a": [.sample(1)]]))
        var album: OpenAlbum? = try session.albums.open("a")
        try await wait { album?.timeline?.photos.count == 1 }
        #expect(album?.isAsked == false && engine.now.open == ["a": 1])
        engine.tell(.albumRead(album: "b", problem: nil))
        engine.tell(.albumRead(album: "a", problem: .Unreachable))
        try await wait { album?.isAsked == true }
        #expect(album?.problem == .Unreachable)

        album?.retry()
        #expect(engine.now.open == ["a": 1] && engine.now.asked == ["a", "a"])
        engine.tell(.albumRead(album: "a", problem: nil))
        try await wait { album?.isAsked == true }
        #expect(album?.problem == nil)
        engine.change { $0.albumPhotos["a"] = [.sample(1), .sample(2)] }
        engine.tell(.libraryChanged)
        try await wait { album?.timeline?.photos.count == 2 }
        album = nil
        try await wait { engine.now.open == ["a": 0] }
    }

    @Test func `shows an album by another order`() async throws {
        let (session, engine) = await session(.init(albumPhotos: ["a": [.sample(1), .sample(2, taken: 0)]]))
        let album = try session.albums.open("a")
        try await wait { album.timeline?.months.count == 2 }
        try await album.show(by: .added)
        #expect(album.order == .added && album.timeline?.hasMonths == false && album.timeline?.months.count == 1)
        engine.change { $0.problem = .NotStored }
        await #expect(throws: Problem.NotStored) { try await album.show(by: .newest) }
        #expect(album.order == .added)
    }

    @Test func `makes an album under the name that was typed`() async {
        let (session, engine) = await session(.init())
        let dealings = AlbumDealings(session: session)
        dealings.ask(.create)
        dealings.name = "  "
        #expect(!dealings.isNamed)
        #expect(await dealings.create() == nil && engine.now.albums.isEmpty)
        dealings.ask(.create)
        dealings.name = " Lake "
        #expect(await dealings.create() == "new" && dealings.question == nil)
        #expect(session.albums.state["new"]?.name == "Lake", "its page finds it")
        engine.change { $0.problem = .NotStored }
        dealings.ask(.create)
        dealings.name = "Sea"
        #expect(await dealings.create() == nil && dealings.problem == .NotStored)
        dealings.ask(.create)
        #expect(dealings.problem == nil && dealings.name.isEmpty)
    }

    @Test func `renames an album unless its name stays`() async {
        let album = Album.sample("a")
        let (session, engine) = await session(.init(albums: [album]))
        let dealings = AlbumDealings(session: session)
        dealings.ask(.rename(album))
        #expect(dealings.name == "Lake")
        engine.change { $0.problem = .NotStored }
        await dealings.rename(album)
        #expect(dealings.problem == nil, "nothing was to be done")
        engine.change { $0.problem = nil }
        dealings.ask(.rename(album))
        dealings.name = "Sea"
        await dealings.rename(album)
        #expect(engine.now.albums.map(\.name) == ["Sea"])
    }

    @Test func `deletes the user's album and leaves that of somebody else`() async {
        let (mine, theirs) = (Album.sample("a"), Album.sample("b", role: .contributor))
        let (session, engine) = await session(.init(albums: [mine, theirs]))
        let dealings = AlbumDealings(session: session)
        dealings.ask(.delete(mine))
        #expect(await dealings.end(mine))
        #expect(engine.now.albums == [theirs])
        engine.change { $0.problem = .Unreachable }
        dealings.ask(.leave(theirs))
        #expect(await !dealings.end(theirs))
        #expect(dealings.problem == .Unreachable && engine.now.albums == [theirs])
        engine.change { $0.problem = nil }
        #expect(await dealings.end(theirs))
        #expect(engine.now.albums.isEmpty)
    }

    @Test func `says whose an album is and who sees it`() {
        var album = Album.sample("a")
        #expect(album.about.isEmpty)
        album.members = 2
        album.isSmart = true
        #expect(album.about.count == 2)
        #expect(Album.sample("a", role: .viewer).about == [String(localized: .albumSharedBy("Ben"))])
    }
}

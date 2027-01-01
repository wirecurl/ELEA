import CoreGraphics
import EleaEngine
import Foundation
import Testing

@testable import Elea

@MainActor
struct ViewerModelTests {
    private func viewer(of key: Int64, _ photos: [Photo]) async throws -> (model: ViewerModel, engine: FakeEngine) {
        let engine = FakeEngine(.init(account: FakeEngine.anna, photos: photos))
        let session = Session(device: "") { engine.opened(for: $0) }
        await session.start()
        return (try #require(ViewerModel(key: key, of: session.library, session: session)), engine)
    }

    private func wait(until isTrue: () -> Bool) async throws {
        for _ in 0..<500 where !isTrue() { try await Task.sleep(for: .milliseconds(10)) }
        #expect(isTrue())
    }

    @Test func `knows the photos beside one`() async throws {
        let (model, _) = try await viewer(of: 2, [.sample(1), .sample(2), .sample(3)])
        #expect(model.photo.key == 2)
        #expect(model.neighbor(of: 2, by: 1)?.key == 3)
        #expect(model.neighbor(of: 2, by: -1)?.key == 1)
        #expect(model.neighbor(of: 1, by: -1) == nil && model.neighbor(of: 3, by: 1) == nil)
        #expect(model.neighbor(of: 9, by: 1) == nil)
        #expect(ViewerModel(key: 9, of: model.photos, session: model.session) == nil)
    }

    @Test func `goes on to the next photo that is left`() async throws {
        let all = (1...5).map { Photo.sample(Int64($0)) }
        let (model, _) = try await viewer(of: 3, all)
        #expect(!model.follow(Timeline(all)))
        #expect(model.follow(Timeline([all[0], all[4]])))
        #expect(model.photo.key == 5)
        #expect(model.follow(Timeline([all[0]])))
        #expect(model.photo.key == 1, "after the last comes the one before")
        #expect(!model.isOver)
        #expect(model.follow(Timeline()))
        #expect(model.isOver)
    }

    @Test func `shows the photo as it is now`() async throws {
        let (model, _) = try await viewer(of: 1, [.sample(1)])
        #expect(model.follow(Timeline([.sample(7), .sample(1, version: 2, isFavorite: true)])))
        #expect(model.photo.isFavorite && model.photo.version == 2)
        #expect(model.neighbor(of: 1, by: -1)?.key == 7)
    }

    @Test func `plays videos by themselves and nothing of photos`() async throws {
        let (model, _) = try await viewer(of: 1, [.sample(1), .sample(2, isVideo: true), .sample(3, isVideo: true)])
        model.begin()
        try await Task.sleep(for: .milliseconds(50))
        #expect(model.playback == nil && !model.failsToPlay)

        model.turn(to: .sample(2, isVideo: true))
        try await wait { model.playback != nil }
        let first = try #require(model.playback)
        #expect(first.isMuted)
        model.mute(false)
        #expect(!first.isMuted)
        // Nothing answers at this address.
        try await wait { model.failsToPlay }

        model.turn(to: .sample(3, isVideo: true))
        #expect(!model.failsToPlay)
        try await wait { model.playback != nil }
        #expect(model.playback !== first && model.playback?.isMuted == false, "the sound stays on")
        model.turn(to: .sample(1))
        #expect(model.playback == nil)
    }

    @Test func `says when a live photo has no motion to play`() async throws {
        let (model, _) = try await viewer(of: 1, [.sample(1, isLive: true), .sample(2)])
        model.playMotion()
        try await wait { model.failsToPlay }
        model.stop()
        #expect(!model.failsToPlay)
        model.turn(to: .sample(2))
        model.playMotion()
        try await Task.sleep(for: .milliseconds(50))
        #expect(!model.failsToPlay)
    }

    @Test func `changes the photo shown and says when that fails`() async throws {
        let (model, engine) = try await viewer(of: 1, [.sample(1), .sample(2, isFavorite: true)])
        await model.toggleFavorite()
        #expect(engine.now.favorites == [1: true])
        engine.change { $0.problem = .NotStored }
        await model.trash()
        #expect(model.problem == .NotStored && engine.now.trashed.isEmpty)
        model.turn(to: .sample(2, isFavorite: true))
        #expect(model.problem == nil)
        engine.change { $0.problem = nil }
        await model.toggleFavorite()
        #expect(engine.now.favorites == [1: true, 2: false])
        await model.trash()
        #expect(engine.now.trashed == [2])
    }

    @Test func `shows names until it closes, and where one face is only on that photo`() async throws {
        let (model, engine) = try await viewer(of: 1, [.sample(1), .sample(2), .sample(3, isVideo: true)])
        engine.change { $0.faces = [1: [.sample("a")], 2: [.sample("b")]] }
        #expect(!model.showsFaces && model.faces == nil)
        model.point(at: PhotoFace(face: .sample("a"), guess: nil, isDrawn: false))
        #expect(model.showsFaces && !model.showsNames)
        model.toggleNames()
        #expect(!model.showsFaces, "what shows one face puts it away")
        model.toggleNames()
        try await wait { model.faces?.all.map(\.id) == ["a"] }
        model.turn(to: .sample(2))
        #expect(model.showsFaces && model.pointed == nil)
        try await wait { model.faces?.all.map(\.id) == ["b"] }
        model.turn(to: .sample(3, isVideo: true))
        #expect(model.showsNames && !model.showsFaces && !model.canFrame)
        model.turn(to: .sample(1))
        model.showsBars = false
        #expect(!model.showsFaces)
    }

    @Test func `adds somebody in the frame put around them`() async throws {
        let (model, engine) = try await viewer(of: 1, [.sample(1), .sample(2)])
        let spot = PhotoSpot()
        spot.photo = CGRect(x: 0, y: 0, width: 400, height: 300)
        model.spot = spot
        model.frame(nil)
        #expect(model.framer == nil, "the faces are not known yet")
        model.wantFaces()
        try await wait { model.canFrame }
        model.frame(nil)
        model.submitFrame()
        #expect(model.dealings.question == nil)
        let framer = try #require(model.framer)
        framer.tap(at: CGPoint(x: 200, y: 150))
        model.submitFrame()
        let frame = try #require(framer.frame)
        let added = NewFace(key: 1, frame: frame, geometry: nil, isShared: false)
        #expect(model.dealings.question == .framed(added) && model.framer != nil)
        model.turn(to: .sample(2))
        #expect(model.framer == nil)

        try await model.session.add(added, of: .new(name: "Ada"))
        #expect(engine.now.said.count == 1 && model.session.notices.current?.undo != nil)
    }

    @Test func `keeps the frame that is moved until that is done`() async throws {
        let (model, engine) = try await viewer(of: 1, [.sample(1)])
        engine.change { $0.faces = [1: [.sample("a")]] }
        let spot = PhotoSpot()
        spot.photo = CGRect(x: 0, y: 0, width: 400, height: 300)
        model.spot = spot
        model.wantFaces()
        try await wait { model.canFrame && model.faces?.all.isEmpty == false }
        model.frame(model.faces?.all.first)
        model.framer?.move(by: CGSize(width: 40, height: 0))
        engine.change { $0.problem = .PictureChanged }
        model.submitFrame()
        try await wait { model.dealings.problem == .PictureChanged }
        #expect(model.framer != nil)
        engine.change { $0.problem = nil }
        model.submitFrame()
        try await wait { model.framer == nil }
        #expect(engine.now.said.count == 1)
    }
}

@MainActor
struct InfoTests {
    private let nice = PhotoPlace(city: "Nice", germanCity: "Nizza", region: "Nice", germanRegion: nil, country: "FR")

    @Test func `names a place in the language of the app`() {
        #expect(nice.name(in: Locale(identifier: "en_US")) == "Nice")
        #expect(nice.surroundings(in: Locale(identifier: "en_US")) == "France")
        #expect(nice.name(in: Locale(identifier: "de_DE")) == "Nizza")
        #expect(nice.surroundings(in: Locale(identifier: "de_DE")) == "Nice, Frankreich")
        let nowhere = PhotoPlace(city: "Atlantis", germanCity: nil, region: nil, germanRegion: nil, country: nil)
        #expect(nowhere.name(in: Locale(identifier: "de_DE")) == "Atlantis" && nowhere.surroundings() == nil)
    }

    @Test func `says how large a file is as far as that is known`() {
        var details = PhotoDetails.sample()
        (details.width, details.height) = (4032, 3024)
        #expect(details.measures(of: .sample(1)) == "4032 × 3024")
        #expect(details.measures(of: .sample(1, isVideo: true)) == "4032 × 3024 · 1:05")
        (details.width, details.fileSize) = (nil, .max)
        #expect(details.measures(of: .sample(1)).isEmpty)
    }
}

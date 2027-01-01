import EleaEngine
import Foundation
import Testing

@testable import Elea

@MainActor
struct BackupTests {
    private struct Setup {
        let session: Session
        let account: FakeEngine
        let engine: FakePhoneBackup
        let photos: FakePhotos
        let sender: FakeSender
        let conditions: FakeConditions
        let staging: Staging
        let courier: FakeCourier
        let backup: Backup
    }

    /// A phone whose owner is signed in, with a backup that follows it.
    private func setup(
        _ photos: FakePhotos,
        engine: FakePhoneBackup = FakePhoneBackup(),
        sender: FakeSender = FakeSender(),
        conditions: FakeConditions = FakeConditions(),
        courier: FakeCourier = FakeCourier(isThere: false)
    ) async -> Setup {
        let account = FakeEngine(.init(account: FakeEngine.anna))
        let session = Session(device: "") { account.opened(for: $0) }
        let staging = Staging(folder: .temporaryDirectory.appending(path: UUID().uuidString))
        let backup = Backup(
            session: session,
            photos: photos,
            sender: sender,
            conditions: conditions,
            staging: staging,
            courier: courier
        ) { _ in engine }
        await session.start()
        Task { await backup.follow() }
        return Setup(
            session: session,
            account: account,
            engine: engine,
            photos: photos,
            sender: sender,
            conditions: conditions,
            staging: staging,
            courier: courier,
            backup: backup
        )
    }

    private func wait(_ what: Comment? = nil, until isTrue: () -> Bool) async throws {
        for _ in 0..<500 where !isTrue() { try await Task.sleep(for: .milliseconds(10)) }
        #expect(isTrue(), what)
    }

    private func names(in folder: URL) -> [String] { (try? FileManager.default.contentsOfDirectory(atPath: folder.path())) ?? [] }

    @Test func `sends what is there and what comes, each once`() async throws {
        let the = await setup(FakePhotos("a", "b"))
        try await wait { the.sender.all.count == 2 }
        #expect(the.sender.all.map(\.id) == ["device/a", "device/b"])
        #expect(the.sender.all.allSatisfy { $0.body == Data(repeating: 7, count: 4) && !$0.mayCost })
        #expect(the.backup.isSending)
        #expect(the.backup.hold == nil)
        #expect(names(in: the.staging.folder).count == 2)

        the.sender.answer("device/a", 201)
        the.sender.answer("device/b", 201)
        try await wait { !the.backup.isSending && the.backup.status?.photosBackedUp == 2 }
        try await wait("nothing stays behind") { names(in: the.staging.folder).isEmpty }

        the.photos.add("c")
        try await wait { the.sender.all.count == 3 }
        #expect(the.photos.now.reads == ["a", "b", "c"])
        #expect(the.photos.now.found == ["a", "b", "c"], "looking one up costs as much as reading it")
        #expect(the.engine.now.begins == 1, "one run does not follow the other by much")
    }

    @Test func `what the server knows is not sent`() async throws {
        let engine = FakePhoneBackup(.init(known: ["hash of a"]))
        let the = await setup(FakePhotos("a"), engine: engine)
        try await wait { the.backup.status?.photosBackedUp == 1 && !the.backup.isBusy }
        #expect(the.sender.all.isEmpty)
        #expect(the.engine.now.reports > 0)
        #expect(names(in: the.staging.folder).isEmpty)
    }

    @Test func `nothing is looked at while it is off, and nothing sent before the person agreed to how much goes where`() async throws {
        let engine = FakePhoneBackup()
        engine.change { $0.settings.isOn = false }
        let photos = FakePhotos("a", access: .unasked)
        photos.change { $0.assets.append(("v", true)) }
        let the = await setup(photos, engine: engine, courier: FakeCourier())
        try await wait { the.backup.state == .off }
        #expect(the.photos.now.looks == 0)

        the.photos.change { $0.decision = .denied }
        #expect(try await the.backup.propose() == nil)
        #expect(the.backup.access == .denied)
        #expect(the.photos.now.looks == 0)

        the.photos.change { $0.access = .all }
        let proposal = try #require(try await the.backup.propose())
        #expect(proposal == BackupProposal(account: FakeEngine.anna, photos: 1, videos: 1))
        the.backup.wake()
        try await wait { !the.backup.isBusy }
        #expect(the.backup.state == .off)
        #expect(the.photos.now.reads.isEmpty && the.sender.all.isEmpty && the.engine.now.begins == 0)
        #expect(the.courier.now.errand == nil)

        await the.backup.turnOn(proposal)
        try await wait { the.sender.all.count == 2 && the.courier.now.errand != nil }

        await the.backup.change { $0.isOn = false }
        #expect(the.backup.state == .off)
        #expect(the.sender.cancelled == [nil])
        #expect(the.engine.now.kept.last == [])
        #expect(names(in: the.staging.folder).isEmpty)
        #expect(!the.backup.isSending)
    }

    @Test func `waits for what it needs and goes on when it is there`() async throws {
        let the = await setup(FakePhotos("a"), conditions: FakeConditions(Conditions(connection: .costly)))
        try await wait { the.backup.hold == .wifi }
        #expect(the.photos.now.reads.isEmpty)
        #expect(the.engine.now.begins == 0, "the server is not asked for nothing")

        the.conditions.change { $0 = Conditions(connection: .free, isLowPower: true) }
        try await wait { the.backup.hold == .lowPower }
        the.conditions.change { $0.isLowPower = false }
        try await wait { the.sender.all.count == 1 && the.backup.hold == nil }
    }

    @Test func `mobile data is used for what it was allowed for`() async throws {
        let engine = FakePhoneBackup()
        engine.change { $0.settings.photosOverMobile = true }
        let photos = FakePhotos("a")
        photos.change { $0.assets.append(("v", true)) }
        let the = await setup(photos, engine: engine, conditions: FakeConditions(Conditions(connection: .costly)))
        try await wait { the.sender.all.count == 1 }
        #expect(the.sender.all.first == .init(id: "device/a", body: Data(repeating: 7, count: 4), mayCost: true))
        the.sender.answer("device/a", 201)
        try await wait { the.backup.hold == .wifi }

        await the.backup.change { $0.photosOverMobile = false }
        #expect(the.sender.cancelled == [nil], "what is on its way was allowed more")
    }

    @Test func `without access it says so and goes on once there is some`() async throws {
        let the = await setup(FakePhotos("a", access: .denied))
        try await wait { the.backup.hold == .access }
        the.photos.change { $0.access = .some }
        the.backup.wake()
        try await wait { the.sender.all.count == 1 }
        #expect(the.backup.access == .some)
        #expect(the.backup.hold == nil)
    }

    @Test func `a server that is away costs one question and no reading`() async throws {
        let engine = FakePhoneBackup(.init(problem: .UnreachableNearby))
        let the = await setup(FakePhotos("a"), engine: engine)
        try await wait { the.backup.hold == .server(.UnreachableNearby) }
        #expect(the.photos.now.reads.isEmpty)

        engine.change { $0.problem = nil }
        the.backup.wake()
        try await wait { !the.backup.isBusy }
        #expect(the.backup.hold == .server(.UnreachableNearby), "it is left alone for now")
        await the.backup.tryNow()
        try await wait { the.sender.all.count == 1 }
    }

    @Test func `what is only in iCloud waits for the charger`() async throws {
        let photos = FakePhotos("a", "b")
        photos.change { $0.failures["a"] = .inCloud }
        let the = await setup(photos)
        try await wait { the.sender.all.map(\.id) == ["device/b"] }
        the.sender.answer("device/b", 201)
        try await wait { the.backup.hold == .charger }
        #expect(the.photos.now.fromCloud.isEmpty)
        #expect(names(in: the.staging.folder).isEmpty)

        the.conditions.change { $0.isCharging = true }
        try await wait { the.sender.all.count == 2 }
        #expect(the.photos.now.fromCloud == ["a"])
    }

    @Test func `what cannot be read rests, and what is gone is left`() async throws {
        let photos = FakePhotos("a", "b")
        photos.change { $0.failures["a"] = .failed }
        let engine = FakePhoneBackup()
        let the = await setup(photos, engine: engine)
        try await wait { the.sender.all.map(\.id) == ["device/b"] }
        the.sender.answer("device/b", nil)
        try await wait { the.backup.hold == .rest }
        #expect(engine.now.resting == ["a", "b"])

        photos.change { $0.assets.removeAll { $0.id == "a" } }
        await the.backup.tryNow()
        try await wait { the.sender.all.count == 2 }
        #expect(engine.now.gone == ["a"])
    }

    @Test func `a file goes on in parts from where it was`() async throws {
        let photos = FakePhotos("a")
        photos.change { $0.size = 10 }
        let engine = FakePhoneBackup()
        engine.change { $0.next["device/a"] = .sample("a", offset: 6, length: 3) }
        let the = await setup(photos, engine: engine)
        try await wait { the.sender.all.count == 1 }
        the.sender.answer("device/a", nil)
        try await wait { the.sender.all.count == 2 }
        #expect(the.sender.all.map(\.body.count) == [10, 3])
        #expect(the.backup.isSending)
        #expect(the.photos.now.reads == ["a"], "it is read once")
        the.sender.answer("device/a", 201)
        try await wait { !the.backup.isSending && names(in: the.staging.folder).isEmpty }
    }

    @Test func `a file that got lost is read again`() async throws {
        let engine = FakePhoneBackup()
        engine.change { $0.next["device/a"] = .sample("a", offset: 1, length: 3) }
        let the = await setup(FakePhotos("a"), engine: engine)
        try await wait { the.sender.all.count == 1 }
        the.staging.remove("device/a")
        the.sender.answer("device/a", nil)
        try await wait { the.sender.all.count == 2 }
        #expect(the.photos.now.reads == ["a", "a"])
    }

    @Test func `takes over what an earlier launch began`() async throws {
        let engine = FakePhoneBackup(.init(useless: ["other/1"]))
        let sender = FakeSender(alive: "device/a", "other/1")
        let photos = FakePhotos("a", "b")
        let the = await setup(photos, engine: engine, sender: sender)
        try await wait { the.sender.all.map(\.id) == ["device/b"] }
        #expect(engine.now.kept.first.map(Set.init) == ["device/a", "other/1"])
        #expect(sender.cancelled == [["other/1"]])
        #expect(photos.now.reads == ["b"])
    }

    @Test func `the system hands over only so much at once`() async throws {
        let photos = FakePhotos()
        photos.change { $0.assets = (0..<100).map { ("\($0)", false) } }
        let the = await setup(photos)
        try await wait { the.sender.all.count >= Staging.mostFiles && !the.backup.isBusy }
        #expect(the.sender.all.count < Staging.mostFiles + 10)
        #expect(the.backup.hold == nil)
        for sent in the.sender.all.prefix(40) { the.sender.answer(sent.id, 201) }
        try await wait { the.sender.all.count > 70 }
    }

    @Test func `ends with the account`() async throws {
        let the = await setup(FakePhotos("a"))
        try await wait { the.sender.all.count == 1 }
        try await the.session.signOut()
        try await wait { the.backup.state == .unknown }
        #expect(the.sender.cancelled == [nil])
        #expect(names(in: the.staging.folder).isEmpty)
        the.photos.add("b")
        the.backup.wake()
        try await wait { !the.backup.isBusy }
        #expect(the.photos.now.reads == ["a"])
    }

    @Test(arguments: ["https://photos.example.com/", "https://elsewhere.example.com/"])
    func `whoever signs in next has to agree anew`(server: String) async throws {
        let courier = FakeCourier()
        let the = await setup(FakePhotos("a"), courier: courier)
        try await wait { the.sender.all.count == 1 && courier.now.errand != nil }
        let proposal = BackupProposal(account: FakeEngine.anna, photos: 1, videos: 0)

        try await the.session.signOut()
        try await wait { the.backup.state == .unknown }
        // As the library forgets it with the account.
        the.engine.change {
            $0 = .init(
                settings: .init(isOn: false, photosOverMobile: false, videosOverMobile: false, onlyWhileCharging: false, screenshots: true)
            )
        }
        try await the.session.signIn(server: server, username: "ben", password: "")
        try await wait { the.backup.state == .off }
        #expect(courier.now.errand == nil, "the extension sends nothing for the account before")

        await the.backup.turnOn(proposal)
        the.photos.add("b")
        the.backup.wake()
        try await wait { !the.backup.isBusy }
        #expect(the.backup.state == .off, "that was for another account")
        #expect(the.sender.all.count == 1)
        #expect(courier.now.errand == nil)

        let another = try #require(try await the.backup.propose())
        #expect(another.account.server == server && another.account.username == "ben")
        await the.backup.turnOn(another)
        try await wait { the.sender.all.count == 3 && courier.now.errand != nil }
    }

    @Test func `ends even the first run with the account it is for`() async throws {
        let (opened, open) = AsyncStream<Void>.makeStream()
        let sender = FakeSender(gate: Task { for await _ in opened { return } })
        let the = await setup(FakePhotos("a"), sender: sender)
        try await wait { sender.isAsked }
        try await the.session.signOut()
        try await wait { the.session.state == .signedOut }
        open.yield()
        try await wait { sender.cancelled == [nil] && the.backup.state == .unknown && !the.backup.isBusy }
        #expect(await sender.sending().isEmpty)
    }

    @Test func `parts from an account another takes the place of at once`() async throws {
        let courier = FakeCourier()
        let the = await setup(FakePhotos("a"), courier: courier)
        try await wait { the.sender.all.count == 1 && courier.now.errand != nil && !the.backup.isBusy }
        the.engine.change {
            $0 = .init(
                settings: .init(isOn: false, photosOverMobile: false, videosOverMobile: false, onlyWhileCharging: false, screenshots: true)
            )
        }
        the.account.change { $0.account = Account(server: "https://photos.example.com/", name: "Ben", username: "ben", isExpired: false) }
        the.account.tell(.accountChanged)
        try await wait { the.backup.state == .off }
        #expect(courier.now.errand == nil)
        #expect(the.sender.cancelled == [nil])
        #expect(await the.sender.sending().isEmpty)
    }

    @Test func `says why it cannot tell what there is to back up`() async throws {
        let engine = FakePhoneBackup(.init(statusProblem: .Failed(details: "the record does not open")))
        engine.change { $0.settings.isOn = false }
        let the = await setup(FakePhotos("a"), engine: engine)
        try await wait { the.session.state == .signedIn(FakeEngine.anna) }
        await #expect(throws: Problem.Failed(details: "the record does not open")) {
            for _ in 0..<100 where try await the.backup.propose() == nil { try await Task.sleep(for: .milliseconds(10)) }
        }
    }

    @Test func `the question names what goes where, and new photos only if the app will see them`() {
        let account = Account(server: "https://photos.example.com/", name: "Anna", username: "anna", isExpired: false)
        let proposal = BackupProposal(account: account, photos: 2, videos: 1)
        for part in [counted(photos: 2, videos: 1), "photos.example.com", "anna"] {
            #expect(proposal.text(tellsOfNew: false).contains(part))
        }
        #expect(proposal.text(tellsOfNew: true).count > proposal.text(tellsOfNew: false).count)
    }

    @Test func `the courier has the errand for as long as the settings let it`() async throws {
        let courier = FakeCourier()
        let the = await setup(FakePhotos("a"), courier: courier)
        try await wait { the.sender.all.count == 1 && !the.backup.isBusy }
        let errand = try #require(courier.now.errand)
        #expect(errand.uploads == URL(string: "https://photos.example.com/api/uploads"))
        #expect(errand.authorization == "Bearer the token")
        #expect(errand.since == Data([1]), "it begins where the app has looked")
        #expect(errand.screenshots && errand.videos && !errand.overMobile)

        the.photos.add("b")
        try await wait { the.sender.all.count == 2 && !the.backup.isBusy }
        #expect(courier.now.errands == 1, "nothing about it changed")

        await the.backup.change { $0.photosOverMobile = true }
        #expect(courier.now.errand?.overMobile == true)
        #expect(courier.now.errand?.videos == false, "they would use mobile data as well")
        await the.backup.change { $0.onlyWhileCharging = true }
        #expect(courier.now.errand == nil)
        await the.backup.change { $0.onlyWhileCharging = false }
        #expect(courier.now.errand != nil)
        await the.backup.change { $0.isOn = false }
        #expect(courier.now.errand == nil)
        #expect(courier.now.dismissals == 2)
    }

    @Test func `the courier goes with the account and with the access to all photos`() async throws {
        let courier = FakeCourier()
        let the = await setup(FakePhotos("a"), courier: courier)
        try await wait { courier.now.errand != nil }
        the.photos.change { $0.access = .some }
        the.backup.wake()
        try await wait { courier.now.errand == nil }
        the.photos.change { $0.access = .all }
        the.backup.wake()
        try await wait { courier.now.errand != nil }
        try await the.session.signOut()
        try await wait { courier.now.errand == nil }
    }

    @Test func `an errand of an earlier launch ends when nobody wants a backup any more`() async throws {
        let engine = FakePhoneBackup()
        engine.change { $0.settings.isOn = false }
        let the = await setup(FakePhotos("a"), engine: engine, courier: FakeCourier())
        try await wait { the.courier.now.dismissals == 1 }
        the.backup.wake()
        try await wait { !the.backup.isBusy }
        #expect(the.courier.now.dismissals == 1)
    }

    @Test func `what the courier sent is not read, and what the app sends it leaves`() async throws {
        let engine = FakePhoneBackup(.init(sentByCourier: ["a"]))
        let the = await setup(FakePhotos("a", "b"), engine: engine, courier: FakeCourier())
        try await wait { the.sender.all.map(\.id) == ["device/b"] && !the.backup.isBusy }
        #expect(the.photos.now.reads == ["b"])
        #expect(the.courier.now.left == ["b"])
        #expect(the.backup.status?.photosBackedUp == 1)
    }

    @Test func `the server is not asked for a backlog, which the courier never sends`() async throws {
        let engine = FakePhoneBackup(.init(backlog: ["a", "b"]))
        let photos = FakePhotos("a", "b")
        let the = await setup(photos, engine: engine, courier: FakeCourier())
        try await wait { the.sender.all.count == 2 && !the.backup.isBusy }
        #expect(engine.now.recognised.isEmpty)
        photos.add("c")
        try await wait { the.sender.all.count == 3 && !the.backup.isBusy }
        #expect(engine.now.recognised == ["c"])
    }

    @Test func `woken by the system it first hears what came of uploads`() async throws {
        let sender = FakeSender(alive: "device/a")
        let the = await setup(FakePhotos("a"), sender: sender)
        try await wait { the.backup.isSending }
        let finished = Task { await the.backup.finish(hear: true) }
        sender.answer("device/a", 201)
        sender.catchUp()
        await finished.value
        #expect(the.backup.status?.photosBackedUp == 1)
    }

    @Test func `hears what came of uploads even if woken while the first run gets ready`() async throws {
        let (opened, open) = AsyncStream<Void>.makeStream()
        let sender = FakeSender(alive: "device/a", gate: Task { for await _ in opened { return } })
        let the = await setup(FakePhotos("a"), sender: sender)
        try await wait { sender.isAsked }
        let finished = Finished()
        let waking = Task {
            await the.backup.finish(hear: true)
            finished.isTrue = true
        }
        open.yield()
        try await wait { the.photos.now.looks > 0 && !the.backup.isBusy }
        try await Task.sleep(for: .milliseconds(50))
        #expect(!finished.isTrue)
        sender.answer("device/a", 201)
        sender.catchUp()
        await waking.value
        #expect(the.backup.status?.photosBackedUp == 1)
    }
}

@MainActor
private final class Finished { var isTrue = false }

struct PlanTests {
    private func settings(photos: Bool = false, videos: Bool = false, charging: Bool = false) -> BackupSettings {
        BackupSettings(isOn: true, photosOverMobile: photos, videosOverMobile: videos, onlyWhileCharging: charging, screenshots: true)
    }

    @Test func `sends new photos on battery, and what takes long at the charger or while the app is open`() {
        let open = Conditions(connection: .free, battery: 0.5)
        #expect(Plan(open, settings()) == .go(Wish(photos: true, videos: true, inCloud: false, backlog: true)))
        let closed = Conditions(connection: .free, battery: 0.5, isOpen: false)
        #expect(Plan(closed, settings()) == .go(Wish(photos: true, videos: true, inCloud: false, backlog: false)))
        let charging = Conditions(connection: .free, isCharging: true, battery: 0.1, isLowPower: true, isOpen: false)
        #expect(Plan(charging, settings()) == .go(Wish(photos: true, videos: true, inCloud: true, backlog: true)))
    }

    @Test func `spares mobile data`() {
        let mobile = Conditions(connection: .costly, isCharging: true)
        #expect(Plan(mobile, settings()) == .hold(.wifi))
        #expect(Plan(mobile, settings(photos: true)) == .go(Wish(photos: true, videos: false, inCloud: false, backlog: true)))
        #expect(Plan(mobile, settings(videos: true)) == .go(Wish(photos: false, videos: true, inCloud: false, backlog: true)))
        #expect(Plan(Conditions(connection: .saving), settings(photos: true, videos: true)) == .hold(.wifi))
        #expect(Plan(Conditions(connection: .none), settings()) == .hold(.connection))
    }

    @Test func `spares the battery`() {
        #expect(Plan(Conditions(connection: .free, isLowPower: true), settings()) == .hold(.lowPower))
        #expect(Plan(Conditions(connection: .free, battery: 0.19), settings()) == .hold(.charger))
        #expect(Plan(Conditions(connection: .free), settings(charging: true)) == .hold(.charger))
        #expect(Plan(Conditions(connection: .free, isCharging: true, isHot: true), settings()) == .hold(.heat))
    }
}

struct StagingTests {
    private let staging = Staging(folder: .temporaryDirectory.appending(path: UUID().uuidString))

    @Test func `cuts out the part a request asks for`() throws {
        try staging.open()
        try Data(0..<10).write(to: staging.file("d/1"))
        #expect(try staging.body(.init(id: "d/1", method: "", url: "", headers: [:], offset: 0, length: 10)) == staging.file("d/1"))
        let part = try staging.body(.init(id: "d/1", method: "", url: "", headers: [:], offset: 4, length: 3))
        #expect(try Data(contentsOf: part) == Data([4, 5, 6]))
        let none = try staging.body(.init(id: "d/1", method: "", url: "", headers: [:], offset: 10, length: 0))
        #expect(try Data(contentsOf: none).isEmpty)
        #expect(throws: CocoaError.self) { try staging.body(.init(id: "d/1", method: "", url: "", headers: [:], offset: 8, length: 3)) }
        #expect(throws: CocoaError.self) { try staging.body(.init(id: "d/2", method: "", url: "", headers: [:], offset: 0, length: 3)) }
        staging.remove("d/1")
        #expect(try FileManager.default.contentsOfDirectory(atPath: staging.folder.path()).isEmpty)
    }

    @Test func `keeps only what is still on its way`() throws {
        try staging.open()
        for url in [staging.draft(), staging.file("d/1"), staging.file("d/2"), staging.file("d/10")] { try Data([1]).write(to: url) }
        _ = try staging.body(.init(id: "d/1", method: "", url: "", headers: [:], offset: 0, length: 0))
        staging.keep(["d/1"])
        #expect(try Set(FileManager.default.contentsOfDirectory(atPath: staging.folder.path())) == ["d-1", "d-1.part"])
    }
}

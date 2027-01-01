import EleaEngine
import Foundation
import Synchronization

@testable import Elea

/// Keeps what is to be backed up in memory, in place of the record in Rust.
nonisolated final class FakePhoneBackup: PhoneBackupProtocol {
    struct Answers {
        var settings = BackupSettings(
            isOn: true,
            photosOverMobile: false,
            videosOverMobile: false,
            onlyWhileCharging: false,
            screenshots: true
        )
        var seen: Data?
        var waiting: [WaitingAsset] = []
        /// Assets that are on their way or done, by their id.
        var sent: Set<String> = []
        var done: Set<String> = []
        var resting: Set<String> = []
        var inCloud: Set<String> = []
        var gone: Set<String> = []
        /// Assets that came with many others.
        var backlog: Set<String> = []
        /// Assets the server was asked for.
        var recognised: [String] = []
        /// Files the server has, by their hash.
        var known: Set<String> = []
        /// What the next request to the server fails with.
        var problem: Problem?
        /// What the record on this device fails with.
        var statusProblem: Problem?
        var wishes: [Wish] = []
        var begins = 0
        var reports = 0
        var kept: [[String]] = []
        var useless: [String] = []
        var answers: [String: UInt16?] = [:]
        /// How an upload goes on after its first answer.
        var next: [String: Upload] = [:]
        var retried: [String?] = []
        var isAway = false
        /// Assets the server got while the app was closed.
        var sentByCourier: Set<String> = []
        var authorization = "Bearer the token"
    }

    private let answers: Mutex<Answers>

    init(_ answers: Answers = Answers()) { self.answers = Mutex(answers) }

    var now: Answers { answers.withLock { $0 } }

    func change(_ change: (inout Answers) -> Void) { answers.withLock { change(&$0) } }

    func settings() throws -> BackupSettings { now.settings }
    func setSettings(settings: BackupSettings) throws { change { $0.settings = settings } }
    func seen() throws -> Data? { now.seen }

    func replace(assets: [PhoneAsset], seen: Data) throws {
        change {
            $0.waiting = assets.map(WaitingAsset.init)
            $0.seen = seen
        }
    }

    func update(assets: [PhoneAsset], gone: [String], seen: Data) throws {
        change {
            $0.waiting += assets.map(WaitingAsset.init)
            $0.gone.formUnion(gone)
            $0.seen = seen
        }
    }

    func next(wish: Wish, limit: UInt32) throws -> [WaitingAsset] {
        change { $0.wishes.append(wish) }
        let now = now
        if now.isAway { return [] }
        let open = now.waiting.filter { asset in
            let id = asset.localId
            return !now.sent.contains(id) && !now.done.contains(id) && !now.resting.contains(id) && !now.gone.contains(id)
                && (asset.isVideo ? wish.videos : wish.photos) && (wish.inCloud || !now.inCloud.contains(id))
        }
        return open.prefix(Int(limit)).map {
            WaitingAsset(
                localId: $0.localId,
                isVideo: $0.isVideo,
                isInCloud: now.inCloud.contains($0.localId),
                isBacklog: now.backlog.contains($0.localId)
            )
        }
    }

    func begin() throws {
        try fail()
        change { $0.begins += 1 }
    }

    func list(localId: String, files: [PhoneFile]) throws -> [FileRole] { now.done.contains(localId) ? [] : files.map(\.role) }

    func recognise(localIds: [String]) throws {
        change {
            $0.recognised += localIds
            $0.done.formUnion($0.sentByCourier.intersection(localIds))
        }
    }

    func access() throws -> UploadAccess {
        UploadAccess(uploads: "https://photos.example.com/api/uploads", authorization: now.authorization)
    }

    func isInCloud(localId: String) throws { change { $0.inCloud.insert(localId) } }
    func isGone(localId: String) throws { change { $0.gone.insert(localId) } }
    func isUnreadable(localId: String) throws { change { $0.resting.insert(localId) } }

    func offer(files: [ReadFile]) throws -> [Verdict] {
        try fail()
        return files.map { file in
            if now.known.contains(file.sha256) {
                change { $0.done.insert(file.localId) }
                return .done
            }
            change { $0.sent.insert(file.localId) }
            return .send(upload: .sample(file.localId, length: file.bytes))
        }
    }

    func answered(id: String, answer: Answer?) throws -> Upload? {
        let localId = String(id.dropFirst("device/".count))
        change { $0.answers[id] = .some(answer?.status) }
        if let next = now.next[id] {
            change { $0.next[id] = nil }
            return next
        }
        change {
            $0.sent.remove(localId)
            if answer?.status == 201 { $0.done.insert(localId) } else { $0.resting.insert(localId) }
        }
        return nil
    }

    func keepSending(ids: [String]) throws -> [String] {
        change {
            $0.kept.append(ids)
            $0.sent = Set(ids.map { String($0.dropFirst("device/".count)) })
        }
        return now.useless
    }

    func status() throws -> BackupStatus {
        let now = now
        if let problem = now.statusProblem { throw problem }
        let left = now.waiting.filter { !now.done.contains($0.localId) && !now.gone.contains($0.localId) }
        return BackupStatus(
            photosLeft: UInt32(left.count { !$0.isVideo }),
            videosLeft: UInt32(left.count { $0.isVideo }),
            inCloud: UInt32(now.inCloud.count),
            photosBackedUp: UInt32(now.done.count),
            videosBackedUp: 0,
            failed: 0,
            deleted: 0,
            succeeded: nil,
            awayUntil: now.isAway ? .max / 2 : nil,
            nextTry: now.resting.isEmpty ? nil : .max / 2
        )
    }

    func failures() throws -> [FailedFile] { [] }
    func retry(localId: String?) throws { change { $0.retried.append(localId) } }

    func wake() throws {
        change {
            $0.resting = []
            $0.isAway = false
        }
    }

    func report() throws { change { $0.reports += 1 } }

    private func fail() throws {
        guard let problem = now.problem else { return }
        change { $0.isAway = true }
        throw problem
    }
}

/// A photo library with these files.
nonisolated final class FakePhotos: PhonePhotos {
    struct Contents {
        var access = PhotoAccess.all
        /// What the person says when asked.
        var decision = PhotoAccess.all
        var assets: [(id: String, isVideo: Bool)] = []
        var failures: [String: ReadFailure] = [:]
        var looks = 0
        /// Assets that were looked up.
        var found: [String] = []
        var reads: [String] = []
        var fromCloud: [String] = []
        /// Bytes of each file.
        var size = 4
        var roles: [FileRole] = [.photo]
    }

    private let contents: Mutex<Contents>
    private let (stream, arrived) = AsyncStream.makeStream(of: Void.self)

    init(_ ids: String..., access: PhotoAccess = .all) {
        contents = Mutex(Contents(access: access, assets: ids.map { ($0, false) }))
    }

    var now: Contents { contents.withLock { $0 } }

    func change(_ change: (inout Contents) -> Void) { contents.withLock { change(&$0) } }

    func add(_ id: String, isVideo: Bool = false) {
        change { $0.assets.append((id, isVideo)) }
        arrived.yield()
    }

    var access: PhotoAccess { now.access }

    func ask() async -> PhotoAccess {
        change { $0.access = $0.decision }
        return now.access
    }

    func arrivals() -> AsyncStream<Void> { stream }

    func changes(since seen: Data?) throws -> PhotoChanges {
        change { $0.looks += 1 }
        let assets = now.assets.map { PhoneAsset(localId: $0.id, isVideo: $0.isVideo, isScreenshot: false, created: 0, modified: 0) }
        guard let known = seen?.first.map(Int.init) else { return .all(assets, seen: Data([UInt8(assets.count)])) }
        return .since(Array(assets.dropFirst(known)), gone: [], seen: Data([UInt8(assets.count)]))
    }

    func find(_ localIds: [String]) -> [String: any PhonePhoto] {
        change { $0.found += localIds }
        let there = Set(now.assets.map(\.id)).intersection(localIds)
        return Dictionary(uniqueKeysWithValues: there.map { ($0, FakePhoto(localId: $0, photos: self)) })
    }

    fileprivate func read(_ role: FileRole, of localId: String, to target: URL, fromCloud: Bool) async throws(ReadFailure) -> ReadFile {
        change { $0.reads.append(localId) }
        if fromCloud { change { $0.fromCloud.append(localId) } } else if let failure = now.failures[localId] { throw failure }
        let bytes = Data(repeating: 7, count: now.size)
        guard (try? bytes.write(to: target)) != nil else { throw .failed }
        return ReadFile(localId: localId, role: role, sha256: "hash of \(localId)", bytes: UInt64(bytes.count))
    }
}

private nonisolated struct FakePhoto: PhonePhoto {
    let localId: String
    let photos: FakePhotos

    var files: [PhoneFile] { photos.now.roles.map { PhoneFile(role: $0, name: localId + ".heic") } }

    func read(_ role: FileRole, to target: URL, fromCloud: Bool) async throws(ReadFailure) -> ReadFile {
        try await photos.read(role, of: localId, to: target, fromCloud: fromCloud)
    }
}

nonisolated final class FakeSender: FileSender {
    struct Sent: Equatable {
        let id: String
        let body: Data
        let mayCost: Bool
    }

    let events: AsyncStream<SenderEvent>
    private let told: AsyncStream<SenderEvent>.Continuation
    private let state = Mutex<(all: [Sent], alive: [String], cancelled: [[String]?], isAsked: Bool)>(([], [], [], false))
    private let gate: Task<Void, Never>?

    /// Before `gate` is done it does not say what is on its way.
    init(alive: String..., gate: Task<Void, Never>? = nil) {
        (events, told) = AsyncStream.makeStream()
        self.gate = gate
        state.withLock { $0.alive = alive }
    }

    var all: [Sent] { state.withLock { $0.all } }
    var cancelled: [[String]?] { state.withLock { $0.cancelled } }
    /// Whether somebody wanted to know what is on its way.
    var isAsked: Bool { state.withLock { $0.isAsked } }
    func sending() async -> [String] {
        state.withLock { $0.isAsked = true }
        await gate?.value
        return state.withLock { $0.alive }
    }

    func send(_ upload: Upload, body: URL, mayCost: Bool) {
        let bytes = (try? Data(contentsOf: body)) ?? Data()
        state.withLock {
            $0.all.append(Sent(id: upload.id, body: bytes, mayCost: mayCost))
            $0.alive.append(upload.id)
        }
    }

    func cancel(_ ids: [String]?) async {
        state.withLock { state in
            state.cancelled.append(ids)
            state.alive.removeAll { ids?.contains($0) ?? true }
        }
    }

    func answer(_ id: String, _ status: UInt16?) {
        state.withLock { $0.alive.removeAll { $0 == id } }
        let answer = status.map { Answer(status: $0, retryAfter: nil, body: Data()) }
        told.yield(.answer(SentAnswer(id: id, answer: answer, mayCost: false)))
    }

    func catchUp() { told.yield(.caughtUp) }
}

nonisolated final class FakeCourier: Courier {
    struct Told: Equatable {
        /// What it has to do, or nothing.
        var errand: Errand?
        var errands = 0
        var dismissals = 0
        var left: [String] = []
    }

    let isThere: Bool
    private let told = Mutex(Told())

    init(isThere: Bool = true) { self.isThere = isThere }

    var now: Told { told.withLock { $0 } }

    func give(_ errand: Errand) {
        told.withLock {
            $0.errand = errand
            $0.errands += 1
        }
    }

    func dismiss() {
        told.withLock {
            $0.errand = nil
            $0.dismissals += 1
        }
    }

    func leave(_ localIds: [String]) { told.withLock { $0.left += localIds } }
}

nonisolated final class FakeConditions: PhoneConditions {
    let changes: AsyncStream<Void>
    private let changed: AsyncStream<Void>.Continuation
    private let state: Mutex<Conditions>

    init(_ conditions: Conditions = Conditions(connection: .free)) {
        (changes, changed) = AsyncStream.makeStream()
        state = Mutex(conditions)
    }

    func now() async -> Conditions { state.withLock { $0 } }

    func change(_ change: (inout Conditions) -> Void) {
        state.withLock { change(&$0) }
        changed.yield()
    }
}

extension WaitingAsset {
    fileprivate nonisolated init(_ asset: PhoneAsset) {
        self.init(localId: asset.localId, isVideo: asset.isVideo, isInCloud: false, isBacklog: false)
    }
}

extension Upload {
    nonisolated static func sample(_ localId: String, offset: UInt64 = 0, length: UInt64) -> Upload {
        Upload(id: "device/" + localId, method: "POST", url: "https://photos.example.com/", headers: [:], offset: offset, length: length)
    }
}

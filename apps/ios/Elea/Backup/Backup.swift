import EleaEngine
import Foundation
import Observation
import UIKit

/// What turning the backup on sends, and where to, for the person to agree to.
struct BackupProposal: Equatable {
    let account: Account
    let photos: UInt32
    let videos: UInt32
}

/// Backs up the photos of the phone: finds what is new, reads each file once and hands it to the system to send.
///
/// Nothing here looks around by the clock. A run begins when the app opens or the system wakes it, when a photo is
/// added, when what it waited for is there, and ends as soon as nothing may go.
@Observable
final class Backup {
    enum State: Equatable {
        /// It is not known yet, or nobody is signed in.
        case unknown
        case off
        case on(BackupSettings, BackupStatus)
    }

    /// What the courier was told since the app started.
    private enum Orders {
        case unknown
        case dismissed
        case errand(Errand)
    }

    private(set) var state = State.unknown
    private(set) var access = PhotoAccess.unasked
    /// Looks for photos or reads them.
    private(set) var isBusy = false
    /// The uploads the system has.
    private var sending: Set<String> = []
    var isSending: Bool { !sending.isEmpty }
    /// What the rest waits for.
    private(set) var hold: Hold?

    @ObservationIgnored private let session: Session
    @ObservationIgnored private let photos: any PhonePhotos
    @ObservationIgnored private let sender: any FileSender
    @ObservationIgnored private let conditions: any PhoneConditions
    @ObservationIgnored private let staging: Staging
    @ObservationIgnored private let courier: any Courier
    @ObservationIgnored private let open: (any EngineProtocol) -> any PhoneBackupProtocol
    @ObservationIgnored private var engine: (any PhoneBackupProtocol)?
    @ObservationIgnored private var account = Session.State.starting
    /// Whose photos it was last told to back up.
    @ObservationIgnored private var owner: Account?
    @ObservationIgnored private var taking: Task<Void, Never>?
    @ObservationIgnored private var preparation: Task<Void, Never>?
    @ObservationIgnored private var isListening = false
    @ObservationIgnored private var hasCaughtUp = false
    @ObservationIgnored private var waiting: [CheckedContinuation<Void, Never>] = []
    @ObservationIgnored private var work: Task<Void, Never>?
    @ObservationIgnored private var isAsked = false
    @ObservationIgnored private var alarm: Task<Void, Never>?
    /// What the server was last in trouble with.
    @ObservationIgnored private var trouble: Problem?
    @ObservationIgnored private var orders = Orders.unknown
    /// When the server last heard that this phone backs up.
    @ObservationIgnored private var begun: ContinuousClock.Instant?

    init(
        session: Session,
        photos: any PhonePhotos = PhotoKitPhotos(),
        sender: any FileSender = SystemSender(),
        conditions: any PhoneConditions = SystemConditions(),
        staging: Staging = .standard,
        courier: any Courier = SystemCourier(),
        open: @escaping (any EngineProtocol) -> any PhoneBackupProtocol = { $0.backup() }
    ) {
        self.session = session
        self.photos = photos
        self.sender = sender
        self.conditions = conditions
        self.staging = staging
        self.courier = courier
        self.open = open
        access = photos.access
    }

    /// Follows who is signed in for as long as the app runs.
    func follow() async {
        for await _ in Observations({ [session] in session.state }) { await catchUp() }
    }

    private func catchUp() async {
        if session.state != account {
            let (state, before) = (session.state, taking)
            account = state
            taking = Task {
                await before?.value
                await take(state)
            }
        }
        await taking?.value
    }

    var settings: BackupSettings? { if case .on(let settings, _) = state { settings } else { nil } }
    var status: BackupStatus? { if case .on(_, let status) = state { status } else { nil } }

    /// Asks for the photos if nobody did yet, and finds out what there is to back up. Nothing if the app may not see them.
    func propose() async throws(Problem) -> BackupProposal? {
        if photos.access == .unasked { access = await photos.ask() } else { access = photos.access }
        guard access.isAny, let engine, case .signedIn(let account) = session.state else { return nil }
        try await look(engine)
        let status = try await blocking { try engine.status() }
        return BackupProposal(account: account, photos: status.photosLeft, videos: status.videosLeft)
    }

    /// Turns the backup on as the person agreed to, which says nothing about another account.
    func turnOn(_ proposal: BackupProposal) async {
        guard session.state == .signedIn(proposal.account) else { return }
        await change { $0.isOn = true }
    }

    func change(_ change: (inout BackupSettings) -> Void) async {
        guard let engine, let before = try? await blocking({ try engine.settings() }) else { return }
        var settings = before
        change(&settings)
        guard settings != before else { return }
        guard (try? await blocking { [settings] in try engine.setSettings(settings: settings) }) != nil else { return }
        // What is on its way was sent under other terms.
        if !settings.isOn || settings.isStricter(than: before) { await stop() }
        await readState()
        await instruct()
        wake()
    }

    /// Tries at once what waits after trouble.
    func tryNow() async {
        guard let engine else { return }
        try? await blocking { try engine.wake() }
        wake()
    }

    func failures() async -> [FailedFile] {
        guard let engine else { return [] }
        return (try? await blocking { try engine.failures() }) ?? []
    }

    /// Sends the files of an asset again, or all that were left out.
    func retry(_ localId: String?) async {
        guard let engine else { return }
        try? await blocking { try engine.retry(localId: localId) }
        await readState()
        wake()
    }

    /// Goes on now, or once more after the run that is under way.
    func wake() {
        // The person may come back from the settings of the system.
        access = photos.access
        isAsked = true
        guard work == nil else { return }
        work = Task(priority: .utility) {
            while isAsked, !Task.isCancelled {
                isAsked = false
                await run()
            }
            work = nil
            // Asked for while the run before was being cancelled.
            if isAsked { wake() }
        }
    }

    /// Goes on and returns when nothing is left to do now, or when the task is cancelled. If the system woke the app to
    /// `hear` what came of uploads, that comes first.
    func finish(hear: Bool = false) async {
        await catchUp()
        if hear, settings != nil, let engine { await prepare(engine) }
        if hear, isListening, !hasCaughtUp { await withCheckedContinuation { waiting.append($0) } }
        hasCaughtUp = false
        wake()
        await withTaskCancellationHandler {
            await work?.value
        } onCancel: {
            Task { await work?.cancel() }
        }
    }

    /// Whether something is left that may go once the phone charges.
    var isLeftForCharger: Bool { status.map { $0.photosLeft + $0.videosLeft > 0 } ?? false }

    private func take(_ account: Session.State) async {
        switch account {
        case .starting: return
        case .signedIn(let account):
            // Who signs in right after somebody signed out may be all that is seen of it.
            if let owner, owner.server != account.server || owner.username != account.username { await leave() }
            owner = account
            engine = (try? session.opened).map(open)
            await readState()
            await instruct()
            wake()
        case .broken, .signedOut, .expired: await leave()
        }
    }

    /// Drops what is under way for the account before, whose token is good for nothing any more.
    private func leave() async {
        owner = nil
        engine = nil
        if preparation != nil || work != nil { await stop() }
        preparation = nil
        state = .unknown
        await instruct()
    }

    /// Finds what the system has from an earlier launch, and hears from now on what comes of it.
    private func prepare(_ engine: any PhoneBackupProtocol) async {
        // A run and the system may both ask for it at once, and neither goes on before it is done.
        let preparation = preparation ?? Task { await recover(engine) }
        self.preparation = preparation
        await preparation.value
    }

    private func recover(_ engine: any PhoneBackupProtocol) async {
        try? staging.open()
        sending = Set(await sender.sending())
        let ids = Array(sending)
        if let useless = try? await blocking({ try engine.keepSending(ids: ids) }), !useless.isEmpty {
            await sender.cancel(useless)
            sending.subtract(useless)
        }
        staging.keep(sending)
        listen()
    }

    private func listen() {
        guard !isListening else { return }
        isListening = true
        Task { [weak self, sender] in for await event in sender.events { await self?.take(event) } }
        Task { [weak self, photos] in for await _ in photos.arrivals() { self?.wake() } }
        Task { [weak self, conditions] in for await _ in conditions.changes { self?.wake() } }
    }

    private func stop() async {
        work?.cancel()
        await work?.value
        await preparation?.value
        await sender.cancel(nil)
        if let engine { _ = try? await blocking { try engine.keepSending(ids: []) } }
        sending = []
        staging.keep([])
    }

    private func run() async {
        guard let engine else { return }
        if settings == nil { await readState() }
        guard let settings, settings.isOn else { return }
        await prepare(engine)
        guard access.isAny else {
            hold = .access
            return
        }
        if hold == .access { hold = nil }
        isBusy = true
        defer { isBusy = false }
        var found: Hold?
        do {
            try await look(engine)
            await instruct()
            await readState()
            found = try await feed(engine, settings)
        } catch let problem as Problem {
            trouble = problem
            found = .server(problem)
        } catch {
            // Cancelled, or the photo library does not answer; the next run looks again.
        }
        if Task.isCancelled { return }
        if sending.isEmpty { try? await blocking { try engine.report() } }
        await readState()
        let isLeft = status.map { $0.photosLeft + $0.videosLeft > 0 } ?? false
        hold = isLeft && !isSending ? found : nil
        setAlarm()
    }

    private var errand: Errand? { if case .errand(let errand) = orders { errand } else { nil } }

    /// Has the courier send what comes while the app is closed. Only with all photos to see it hears of new ones, and it
    /// does not know whether the phone charges.
    private func instruct() async {
        guard courier.isThere else { return }
        let courier = courier
        guard let engine, let settings, settings.isOn, !settings.onlyWhileCharging, photos.access == .all else {
            if case .dismissed = orders { return }
            try? await blocking { courier.dismiss() }
            orders = .dismissed
            return
        }
        guard let (access, seen) = try? await blocking({ (try engine.access(), try engine.seen()) }), let seen,
            let uploads = URL(string: access.uploads)
        else { return }
        let errand = Errand(
            uploads: uploads,
            authorization: access.authorization,
            screenshots: settings.screenshots,
            // Whether it may cost is said for all it sends.
            videos: settings.videosOverMobile || !settings.photosOverMobile,
            overMobile: settings.photosOverMobile,
            since: seen
        )
        if let given = self.errand, given.isSame(as: errand) { return }
        try? await blocking { courier.give(errand) }
        orders = .errand(errand)
    }

    /// Takes in what changed in the photo library.
    private func look(_ engine: any PhoneBackupProtocol) async throws(Problem) {
        let photos = photos
        try await blocking {
            switch try photos.changes(since: try engine.seen()) {
            case .all(let assets, let seen): try engine.replace(assets: assets, seen: seen)
            case .since(let assets, let gone, let seen): try engine.update(assets: assets, gone: gone, seen: seen)
            }
        }
    }

    /// Reads and hands over files until the system has enough or nothing more may go. Returns what the rest waits for.
    private func feed(_ engine: any PhoneBackupProtocol, _ settings: BackupSettings) async throws -> Hold? {
        while !staging.isFull {
            try Task.checkCancellation()
            let now = await conditions.now()
            let wish: Wish
            switch Plan(now, settings) {
            case .go(let allowed): wish = allowed
            case .hold(let hold): return hold
            }
            guard staging.hasRoom else { return .storage }
            let assets = try await blocking { try engine.next(wish: wish, limit: 10) }
            if assets.isEmpty { return rest(now) }
            // Reading a file is wasted while the server is away.
            if begun.map({ $0.duration(to: .now) > .seconds(15 * 60) }) ?? true {
                try await blocking { try engine.begin() }
                begun = .now
                continue
            }
            do { try await send(assets, engine, settings) } catch {
                begun = nil
                throw error
            }
            await readState()
        }
        return nil
    }

    /// Why nothing goes although it might by the conditions.
    private func rest(_ now: Conditions) -> Hold {
        if status?.awayUntil != nil { return .server(trouble ?? .Unreachable) }
        if status?.nextTry != nil { return .rest }
        return now.connection == .free ? .charger : .wifi
    }

    private func send(_ assets: [WaitingAsset], _ engine: any PhoneBackupProtocol, _ settings: BackupSettings) async throws {
        let photos = photos
        let found = try await blocking { photos.find(assets.map(\.localId)) }
        // The courier leaves a backlog to the app.
        if errand != nil { try await recognise(assets.filter { !$0.isBacklog }.map(\.localId), found, engine) }
        var drafts: [(file: ReadFile, draft: URL, mayCost: Bool)] = []
        defer { for (_, draft, _) in drafts { try? FileManager.default.removeItem(at: draft) } }
        for asset in assets {
            let mayCost = asset.isVideo ? settings.videosOverMobile : settings.photosOverMobile
            for (file, draft) in try await read(asset, found[asset.localId], engine) { drafts.append((file, draft, mayCost)) }
        }
        let files = drafts.map(\.file)
        if files.isEmpty { return }
        let verdicts = try await blocking { try engine.offer(files: files) }
        if errand != nil {
            let courier = courier
            try? await blocking { courier.leave(files.map(\.localId)) }
        }
        for ((_, draft, mayCost), verdict) in zip(drafts, verdicts) {
            guard case .send(let upload) = verdict else { continue }
            let file = staging.file(upload.id)
            try? FileManager.default.removeItem(at: file)
            try? FileManager.default.moveItem(at: draft, to: file)
            await hand(upload, mayCost: mayCost, engine)
        }
    }

    /// Finds what the courier sent, so that it is not read any more.
    private func recognise(
        _ ids: [String],
        _ found: [String: any PhonePhoto],
        _ engine: any PhoneBackupProtocol
    ) async throws {
        if ids.isEmpty { return }
        try await blocking {
            for id in ids {
                if let files = found[id]?.files, !files.isEmpty { _ = try engine.list(localId: id, files: files) }
            }
            try engine.recognise(localIds: ids)
        }
    }

    /// The files of an asset the server may lack, or none if one of them cannot be read now.
    private func read(
        _ asset: WaitingAsset,
        _ photo: (any PhonePhoto)?,
        _ engine: any PhoneBackupProtocol
    ) async throws -> [(ReadFile, URL)] {
        let id = asset.localId
        guard let photo else {
            try await blocking { try engine.isGone(localId: id) }
            return []
        }
        // While an asset is being added the library may not know its files yet.
        let files = photo.files
        guard !files.isEmpty else {
            try await blocking { try engine.isUnreadable(localId: id) }
            return []
        }
        var read: [(ReadFile, URL)] = []
        do {
            for role in try await blocking({ try engine.list(localId: id, files: files) }) {
                let draft = staging.draft()
                do { read.append((try await photo.read(role, to: draft, fromCloud: asset.isInCloud), draft)) } catch {
                    try? FileManager.default.removeItem(at: draft)
                    throw error
                }
            }
            return read
        } catch {
            for (_, draft) in read { try? FileManager.default.removeItem(at: draft) }
            switch error as? ReadFailure {
            case .inCloud: try await blocking { try engine.isInCloud(localId: id) }
            case .failed: try await blocking { try engine.isUnreadable(localId: id) }
            case .cancelled: throw CancellationError()
            case nil: throw error
            }
            return []
        }
    }

    private func hand(_ upload: Upload, mayCost: Bool, _ engine: any PhoneBackupProtocol) async {
        let staging = staging
        guard let body = try? await blocking({ try staging.body(upload) }) else {
            // The file is gone, so it is read again.
            staging.remove(upload.id)
            sending.remove(upload.id)
            let ids = Array(sending)
            _ = try? await blocking { try engine.keepSending(ids: ids) }
            return
        }
        sender.send(upload, body: body, mayCost: mayCost)
        sending.insert(upload.id)
    }

    private func take(_ event: SenderEvent) async {
        switch event {
        case .answer(let sent): await take(sent)
        case .caughtUp:
            hasCaughtUp = true
            for waiter in waiting { waiter.resume() }
            waiting = []
        }
    }

    private func take(_ sent: SentAnswer) async {
        guard let engine else { return }
        let next = try? await blocking { try engine.answered(id: sent.id, answer: sent.answer) }
        if let next {
            await hand(next, mayCost: sent.mayCost, engine)
        } else {
            staging.remove(sent.id)
            sending.remove(sent.id)
        }
        await readState()
        // Not for each one: looking for the next costs more than sending it.
        if sending.count <= Staging.mostFiles / 2 { wake() }
    }

    private func readState() async {
        guard let engine else { return }
        let read = try? await blocking { (try engine.settings(), try engine.status()) }
        guard let (settings, status) = read else { return }
        let new: State = settings.isOn ? .on(settings, status) : .off
        if new != state { state = new }
    }

    /// After trouble it goes on by itself while the app is open; closed, the system wakes it when it sees fit.
    private func setAlarm() {
        alarm?.cancel()
        guard hold != nil, let retry = status?.awayUntil ?? status?.nextTry else { return }
        let wait = Duration.milliseconds(max(retry - Int64(Date.now.timeIntervalSince1970 * 1000), 0) + 500)
        alarm = Task { [weak self] in
            guard (try? await Task.sleep(for: wait, tolerance: .seconds(10))) != nil else { return }
            self?.wake()
        }
    }
}

extension BackupSettings {
    /// Whether this forbids something the `other` settings allow.
    fileprivate func isStricter(than other: BackupSettings) -> Bool {
        !photosOverMobile && other.photosOverMobile || !videosOverMobile && other.videosOverMobile
            || onlyWhileCharging && !other.onlyWhileCharging || !screenshots && other.screenshots
    }
}

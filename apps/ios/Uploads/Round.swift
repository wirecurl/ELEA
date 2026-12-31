import Foundation
import Photos
import Synchronization

/// One time the system lets the extension work.
nonisolated struct Round {
    /// More new assets at once are a backlog, which the app sends while the phone charges.
    private static let backlog = 200

    /// How far it came, kept for the next round.
    private struct Progress: Codable {
        let errand: UUID
        var seen: Data
        /// Assets for which there was no job yet.
        var left: [String] = []

        private static let key = "progress"

        static func kept() -> Progress? {
            UserDefaults.standard.data(forKey: key).flatMap { try? JSONDecoder().decode(Progress.self, from: $0) }
        }

        func keep() throws { UserDefaults.standard.set(try JSONEncoder().encode(self), forKey: Self.key) }
    }

    private struct File {
        let facts: PhotoFacts
        let resource: PHAssetResource
    }

    private let errand: Errand
    private let library = PHPhotoLibrary.shared()
    private var progress: Progress

    init(_ errand: Errand) {
        self.errand = errand
        progress = Progress.kept().flatMap { $0.errand == errand.id ? $0 : nil } ?? Progress(errand: errand.id, seen: errand.since)
    }

    /// Returns whether nothing is left to do until the photo library changes again.
    mutating func run(isEnding: () -> Bool) async throws -> Bool {
        try await close()
        try look()
        try progress.keep()
        if ProcessInfo.processInfo.isLowPowerModeEnabled { return true }

        let open = openJobs()
        let files = progress.left.map { ($0, self.files(of: $0)) }
        let all = open.map(\.facts) + files.flatMap { $1.map(\.facts) }
        if all.isEmpty {
            progress.left = []
            try progress.keep()
            return true
        }
        let known = try await errand.known(of: all)
        try await cancel(open.filter { known.contains($0.facts) }.map(\.job))
        let isOpen = Set(open.map(\.facts))
        for (id, files) in files {
            if isEnding() { return false }
            var missing = files.filter { !known.contains($0.facts) && !isOpen.contains($0.facts) }
            // Fetching the original only to send it on costs twice, so the app does that while the phone charges.
            for file in missing where await !Self.isHere(file.resource) {
                missing = []
                break
            }
            guard try await send(missing) else { break }
            progress.left.removeAll { $0 == id }
            try progress.keep()
        }
        return progress.left.isEmpty && openJobs().isEmpty
    }

    /// Makes room: what failed goes once more, what is done or failed again is closed. The app looks after the latter.
    private func close() async throws {
        let failed = Self.jobs(for: .retry)
        try await library.performChanges {
            for job in failed {
                guard let file = file(of: job) else { continue }
                PHAssetResourceUploadJobChangeRequest(for: job)?.retry(destination: errand.request(for: file.facts))
            }
        }
        let done = Self.jobs(for: .acknowledge)
        try await library.performChanges {
            for job in done { PHAssetResourceUploadJobChangeRequest(for: job)?.acknowledge() }
        }
    }

    /// Finds what came into the photo library.
    private mutating func look() throws {
        guard let seen = try NSKeyedUnarchiver.unarchivedObject(ofClass: PHPersistentChangeToken.self, from: progress.seen) else { return }
        var (last, new, gone) = (seen, [String](), Set<String>())
        do {
            for change in try library.fetchPersistentChanges(since: seen) {
                let details = try change.changeDetails(for: .asset)
                new += details.insertedLocalIdentifiers
                gone.formUnion(details.deletedLocalIdentifiers)
                last = change.changeToken
            }
        } catch let error as PHPhotosError where [.persistentChangeTokenExpired, .persistentChangeDetailsUnavailable].contains(error.code) {
            // The app looks through all there is.
            (last, new) = (library.currentChangeToken, [])
        }
        if new.count > Self.backlog { new = [] }
        progress.left = (progress.left + new).filter { !gone.contains($0) }
        progress.seen = try NSKeyedArchiver.archivedData(withRootObject: last, requiringSecureCoding: true)
    }

    private func files(of localId: String) -> [File] {
        guard let asset = PHAsset.fetchAssets(withLocalIdentifiers: [localId], options: PHAsset.own).firstObject,
            errand.screenshots || !asset.isScreenshot, errand.videos || asset.mediaType != .video
        else { return [] }
        return asset.files.map { Self.file($0.role, $0.resource, of: asset) }
    }

    private func file(of job: PHAssetResourceUploadJob) -> File? {
        guard let resource = PHAssetResource.assetResource(forUploadJob: job), let role = PhotoRole(resource.type),
            let asset = PHAsset.fetchAssets(withLocalIdentifiers: [resource.assetLocalIdentifier], options: PHAsset.own).firstObject
        else { return nil }
        return Self.file(role, resource, of: asset)
    }

    private static func file(_ role: PhotoRole, _ resource: PHAssetResource, of asset: PHAsset) -> File {
        let facts = PhotoFacts(
            localId: asset.localIdentifier,
            role: role,
            name: resource.filename,
            created: asset.creationDate,
            isScreenshot: asset.isScreenshot
        )
        return File(facts: facts, resource: resource)
    }

    private func openJobs() -> [(job: PHAssetResourceUploadJob, facts: PhotoFacts)] {
        Self.jobs(for: .process).compactMap { job in file(of: job).map { (job, $0.facts) } }
    }

    private static func jobs(for action: PHAssetResourceUploadJob.Action) -> [PHAssetResourceUploadJob] {
        let jobs = PHAssetResourceUploadJob.fetchJobs(action: action, options: nil)
        return (0..<jobs.count).map { jobs.object(at: $0) }
    }

    private func cancel(_ jobs: [PHAssetResourceUploadJob]) async throws {
        if jobs.isEmpty { return }
        try await library.performChanges {
            for job in jobs { PHAssetResourceUploadJobChangeRequest(for: job)?.cancel() }
        }
    }

    /// Hands the files of an asset to the system. Returns whether there was room for them.
    private func send(_ files: [File]) async throws -> Bool {
        if files.isEmpty { return true }
        do {
            try await library.performChanges {
                for file in files {
                    _ = PHAssetResourceUploadJobChangeRequest.creationRequestForJob(
                        destination: errand.request(for: file.facts),
                        resource: file.resource
                    )
                }
            }
            return true
        } catch let error as PHPhotosError where error.code == .limitExceeded {
            return false
        }
    }

    /// Whether the phone holds the file itself; the first bytes tell.
    private static func isHere(_ resource: PHAssetResource) async -> Bool {
        let options = PHAssetResourceRequestOptions()
        options.isNetworkAccessAllowed = false
        let manager = PHAssetResourceManager.default()
        let request = Mutex<PHAssetResourceDataRequestID?>(nil)
        let isHere = await withCheckedContinuation { continuation in
            let waiting = Mutex<CheckedContinuation<Bool, Never>?>(continuation)
            let answer = { @Sendable (isHere: Bool) in waiting.withLock { $0.take() }?.resume(returning: isHere) ?? () }
            let id = manager.requestData(for: resource, options: options) { _ in
                answer(true)
            } completionHandler: { error in
                answer(error == nil)
            }
            request.withLock { $0 = id }
        }
        if let id = request.withLock({ $0 }) { manager.cancelDataRequest(id) }
        return isHere
    }
}

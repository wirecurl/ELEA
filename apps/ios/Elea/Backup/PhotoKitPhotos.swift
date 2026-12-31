import CryptoKit
import EleaEngine
import Foundation
import Photos
import Synchronization

nonisolated final class PhotoKitPhotos: NSObject, PhonePhotos {
    private let arrived = Mutex<AsyncStream<Void>.Continuation?>(nil)

    var access: PhotoAccess { PhotoAccess(PHPhotoLibrary.authorizationStatus(for: .readWrite)) }

    func ask() async -> PhotoAccess { PhotoAccess(await PHPhotoLibrary.requestAuthorization(for: .readWrite)) }

    func arrivals() -> AsyncStream<Void> {
        let (stream, continuation) = AsyncStream.makeStream(of: Void.self, bufferingPolicy: .bufferingNewest(1))
        let isFirst = arrived.withLock { arrived in
            defer { arrived = continuation }
            return arrived == nil
        }
        if isFirst { PHPhotoLibrary.shared().register(self) }
        return stream
    }

    func changes(since seen: Data?) throws -> PhotoChanges {
        let library = PHPhotoLibrary.shared()
        // Of photos the person picks one by one the library tells no changes.
        guard access == .all, let seen, let token = Self.token(from: seen) else { return try everything() }
        do {
            var changed = Set<String>()
            var gone = Set<String>()
            var last = token
            for change in try library.fetchPersistentChanges(since: token) {
                let details = try change.changeDetails(for: .asset)
                changed.formUnion(details.insertedLocalIdentifiers)
                changed.formUnion(details.updatedLocalIdentifiers)
                gone.formUnion(details.deletedLocalIdentifiers)
                last = change.changeToken
            }
            changed.subtract(gone)
            let assets = Self.assets(PHAsset.fetchAssets(withLocalIdentifiers: Array(changed), options: Self.options))
            return .since(assets, gone: Array(gone), seen: try Self.data(last))
        } catch let error as PHPhotosError where [.persistentChangeTokenExpired, .persistentChangeDetailsUnavailable].contains(error.code) {
            return try everything()
        }
    }

    func files(of localId: String) -> [PhoneFile]? {
        guard let asset = Self.asset(localId) else { return nil }
        return Self.resources(of: asset).map { PhoneFile(role: $0.role, name: $0.resource.originalFilename) }
    }

    func read(_ role: FileRole, of localId: String, to target: URL, fromCloud: Bool) async throws(ReadFailure) -> ReadFile {
        guard let asset = Self.asset(localId),
            let resource = Self.resources(of: asset).first(where: { $0.role == role })?.resource,
            FileManager.default.createFile(atPath: target.path(percentEncoded: false), contents: nil),
            let file = try? FileHandle(forWritingTo: target)
        else { throw .failed }
        let options = PHAssetResourceRequestOptions()
        options.isNetworkAccessAllowed = fromCloud
        let reading = Reading(file: file)
        let request = Mutex<PHAssetResourceDataRequestID?>(nil)
        let error: (any Error)? = await withTaskCancellationHandler {
            await withCheckedContinuation { continuation in
                let id = PHAssetResourceManager.default().requestData(for: resource, options: options) { data in
                    reading.take(data)
                } completionHandler: { error in
                    continuation.resume(returning: error)
                }
                request.withLock { $0 = id }
                if Task.isCancelled { PHAssetResourceManager.default().cancelDataRequest(id) }
            }
        } onCancel: {
            if let id = request.withLock({ $0 }) { PHAssetResourceManager.default().cancelDataRequest(id) }
        }
        let read = reading.end()
        if Task.isCancelled { throw .cancelled }
        if let error {
            throw (error as? PHPhotosError)?.code == .networkAccessRequired ? .inCloud : .failed
        }
        guard let read, read.bytes > 0 else { throw .failed }
        return ReadFile(localId: localId, role: role, sha256: read.sha256, bytes: read.bytes)
    }

    private func everything() throws -> PhotoChanges {
        // Asked for first: what changes meanwhile comes once more with the next changes.
        let seen = try Self.data(PHPhotoLibrary.shared().currentChangeToken)
        return .all(Self.assets(PHAsset.fetchAssets(with: Self.options)), seen: seen)
    }

    /// All that is the person's own, without what others share with them in albums.
    private static var options: PHFetchOptions {
        let options = PHFetchOptions()
        options.includeAssetSourceTypes = .typeUserLibrary
        options.includeAllBurstAssets = true
        return options
    }

    private static func assets(_ found: PHFetchResult<PHAsset>) -> [PhoneAsset] {
        var assets: [PhoneAsset] = []
        assets.reserveCapacity(found.count)
        found.enumerateObjects { asset, _, _ in
            guard asset.mediaType == .image || asset.mediaType == .video else { return }
            let created = asset.creationDate ?? asset.modificationDate ?? .distantPast
            assets.append(
                PhoneAsset(
                    localId: asset.localIdentifier,
                    isVideo: asset.mediaType == .video,
                    isScreenshot: asset.mediaSubtypes.contains(.photoScreenshot),
                    created: created.milliseconds,
                    modified: (asset.modificationDate ?? created).milliseconds
                )
            )
        }
        return assets
    }

    private static func asset(_ localId: String) -> PHAsset? {
        PHAsset.fetchAssets(withLocalIdentifiers: [localId], options: options).firstObject
    }

    /// The files the server takes, each role once.
    private static func resources(of asset: PHAsset) -> [(role: FileRole, resource: PHAssetResource)] {
        PHAssetResource.assetResources(for: asset).reduce(into: []) { files, resource in
            guard let role = FileRole(resource.type), !files.contains(where: { $0.role == role }) else { return }
            files.append((role, resource))
        }
    }

    private static func token(from data: Data) -> PHPersistentChangeToken? {
        try? NSKeyedUnarchiver.unarchivedObject(ofClass: PHPersistentChangeToken.self, from: data)
    }

    private static func data(_ token: PHPersistentChangeToken) throws -> Data {
        try NSKeyedArchiver.archivedData(withRootObject: token, requiringSecureCoding: true)
    }
}

extension PhotoKitPhotos: PHPhotoLibraryChangeObserver {
    func photoLibraryDidChange(_ change: PHChange) { _ = arrived.withLock { $0?.yield() } }
}

/// Writes and hashes what arrives of a file.
private nonisolated final class Reading: Sendable {
    private struct State {
        var hash = SHA256()
        var bytes: UInt64 = 0
        var isWritten = true
    }

    private let file: FileHandle
    private let state = Mutex(State())

    init(file: FileHandle) { self.file = file }

    func take(_ data: Data) {
        state.withLock { state in
            guard state.isWritten else { return }
            state.isWritten = (try? file.write(contentsOf: data)) != nil
            state.hash.update(data: data)
            state.bytes += UInt64(data.count)
        }
    }

    /// Nil when not all of it could be written.
    func end() -> (sha256: String, bytes: UInt64)? {
        let isClosed = (try? file.close()) != nil
        return state.withLock { state in
            guard state.isWritten, isClosed else { return nil }
            return (state.hash.finalize().map { String(format: "%02x", $0) }.joined(), state.bytes)
        }
    }
}

extension PhotoAccess {
    fileprivate nonisolated init(_ status: PHAuthorizationStatus) {
        self =
            switch status {
            case .authorized: .all
            case .limited: .some
            case .notDetermined: .unasked
            default: .denied
            }
    }
}

extension FileRole {
    fileprivate nonisolated init?(_ type: PHAssetResourceType) {
        switch type {
        case .photo: self = .photo
        case .video: self = .video
        case .alternatePhoto: self = .alternatePhoto
        case .pairedVideo: self = .pairedVideo
        case .fullSizePhoto: self = .fullSizePhoto
        case .fullSizeVideo: self = .fullSizeVideo
        case .fullSizePairedVideo: self = .fullSizePairedVideo
        default: return nil
        }
    }
}

extension Date {
    fileprivate nonisolated var milliseconds: Int64 { Int64((timeIntervalSince1970 * 1000).rounded()) }
}

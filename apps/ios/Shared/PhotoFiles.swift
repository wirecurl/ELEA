import Foundation
import Photos

/// What a file is to its photo or video, as the server calls it.
nonisolated enum PhotoRole: String, Codable, Sendable {
    case photo, video, alternatePhoto, pairedVideo, fullSizePhoto, fullSizeVideo, fullSizePairedVideo

    init?(_ type: PHAssetResourceType) {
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

extension PHAsset {
    /// All that is the person's own, without what others share with them in albums.
    nonisolated static var own: PHFetchOptions {
        let options = PHFetchOptions()
        options.includeAssetSourceTypes = .typeUserLibrary
        options.includeAllBurstAssets = true
        return options
    }

    /// The files the server takes, each role once.
    nonisolated var files: [(role: PhotoRole, resource: PHAssetResource)] {
        PHAssetResource.assetResources(for: self).reduce(into: []) { files, resource in
            guard let role = PhotoRole(resource.type), !files.contains(where: { $0.role == role }) else { return }
            files.append((role, resource))
        }
    }

    nonisolated var isScreenshot: Bool { mediaSubtypes.contains(.photoScreenshot) }
}

import EleaEngine
import Foundation
import Photos

/// Sends new photos while the app is closed.
nonisolated protocol Courier: Sendable {
    /// Whether there is one on this phone.
    var isThere: Bool { get }
    /// Gives it the errand, or one that takes its place.
    func give(_ errand: Errand)
    /// It is to do nothing more, and what it has not sent yet stays here.
    func dismiss()
    /// The app sends these assets itself.
    func leave(_ localIds: [String])
}

/// The extension that PhotoKit runs. Only from iOS 27 on can it be kept off mobile data.
nonisolated struct SystemCourier: Courier {
    var isThere: Bool { if #available(iOS 27, *) { true } else { false } }

    func give(_ errand: Errand) {
        guard #available(iOS 27, *) else { return }
        let library = PHPhotoLibrary.shared()
        let options = PHAssetResourceUploadJobOptions()
        options.preventsExpensiveNetworkAccess = !errand.overMobile
        // Without it new photos wait for the app, as on an older iOS.
        do {
            var errand = errand
            // For the same sign-in it goes on where it was.
            if let before = try Errand.given(), before.authorization == errand.authorization { errand.id = before.id }
            try errand.give()
            if library.uploadJobExtensionEnabled {
                try library.setUploadJobExtensionOptions(options)
            } else {
                try library.enableUploadJobExtension(with: options)
            }
        } catch {
            try? Errand.takeBack()
        }
    }

    func dismiss() {
        guard #available(iOS 27, *) else { return }
        try? Errand.takeBack()
        guard PHPhotoLibrary.authorizationStatus(for: .readWrite) == .authorized, PHPhotoLibrary.shared().uploadJobExtensionEnabled else {
            return
        }
        cancel { _ in true }
        try? PHPhotoLibrary.shared().disableUploadJobExtension()
    }

    func leave(_ localIds: [String]) {
        guard #available(iOS 27, *) else { return }
        let ids = Set(localIds)
        cancel { PHAssetResource.assetResource(forUploadJob: $0).map { ids.contains($0.assetLocalIdentifier) } ?? false }
    }

    @available(iOS 27, *)
    private func cancel(_ isMeant: (PHAssetResourceUploadJob) -> Bool) {
        let open = PHAssetResourceUploadJob.fetchJobs(action: .process, options: nil)
        let jobs = (0..<open.count).map { open.object(at: $0) }.filter(isMeant)
        if jobs.isEmpty { return }
        try? PHPhotoLibrary.shared().performChangesAndWait {
            for job in jobs { PHAssetResourceUploadJobChangeRequest(for: job)?.cancel() }
        }
    }
}

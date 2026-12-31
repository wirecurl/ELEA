import ExtensionFoundation
import Foundation
import Photos
import Synchronization

/// Sends new photos while the app is closed. iOS decides when it runs and when the files go.
@main
final class UploadExtension: PHBackgroundResourceUploadJobExtension, Sendable {
    private let isEnding = Atomic<Bool>(false)

    required init() {}

    func processJobs() async -> PHBackgroundResourceUploadProcessingResult {
        // The process may stay for the next round, and a notice only ends the one it came in.
        isEnding.store(false, ordering: .releasing)
        do {
            guard let errand = try Errand.given() else { return .completed }
            var round = Round(errand)
            return try await round.run { isEnding.load(ordering: .acquiring) } ? .completed : .processing
        } catch {
            return .failure
        }
    }

    func willTerminate() async { isEnding.store(true, ordering: .releasing) }
}

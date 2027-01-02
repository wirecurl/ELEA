import EleaEngine
import Foundation

/// An edit shows at once, reaches the server when it can, and is told with a way to take it back. The original stays.
extension Session {
    /// Opens a photo to be edited, or says why it does not open here.
    func openEditor(of key: Int64) async throws(Problem) -> Opening {
        let engine = try opened
        return try await blocking { try engine.openEditor(key: key) }
    }

    func editStatus(of key: Int64) async throws(Problem) -> EditStatus {
        let engine = try opened
        return try await blocking { try engine.editStatus(key: key) }
    }

    func save(_ editor: PhotoEditor) async throws(Problem) {
        tell(try await blocking { try editor.save() }, String(localized: .editSaved))
    }

    func resetEdits(of keys: [Int64]) async throws(Problem) {
        let engine = try opened
        tell(try await blocking { try engine.resetEdits(keys: keys) }, String(localized: .editResetDone))
    }

    func lookOffers() async throws(Problem) -> LookOffers {
        let engine = try opened
        return try await blocking { try engine.lookOffers() }
    }

    /// Asks the server for the presets, as far as it can be asked.
    func refreshPresets() {
        try? opened.refreshPresets()
    }

    private func tell(_ edited: Edited, _ done: String) {
        guard edited.count > 0 else { return }
        notices.tell(done) { [weak self] in
            guard let self else { return }
            do throws(Problem) {
                let engine = try opened
                try await blocking { try engine.undoEdits(undo: edited.undo) }
            } catch {
                notices.tell(error.message)
            }
        }
    }
}

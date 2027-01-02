import Observation

/// Saves an edit once it has all that is to be part of it, which the server may take minutes to find.
@Observable
final class EditSaving {
    /// Nil unless it waits for that.
    private var waiting: Task<Void, Never>?

    @ObservationIgnored private let desk: EditDesk
    @ObservationIgnored private let search: MaskSearch

    init(_ desk: EditDesk, once search: MaskSearch) { (self.desk, self.search) = (desk, search) }

    var isWaiting: Bool { waiting != nil }
    var isPossible: Bool { desk.canSave || search.isAwaited }

    func save(then done: @escaping () -> Void) {
        guard !isWaiting else { return }
        waiting = Task {
            let isWhole = await search.settle()
            if Task.isCancelled { return }
            waiting = nil
            if isWhole, desk.canSave, await desk.save() { done() }
        }
    }

    /// Nothing is saved any more once what is looked for comes; what is being saved already goes on.
    func giveUp() {
        waiting?.cancel()
        waiting = nil
    }
}

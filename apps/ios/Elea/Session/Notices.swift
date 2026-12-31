import Observation
import UIKit

/// Short words about what was done, which go by themselves.
@Observable
final class Notices {
    struct Notice {
        let text: String
        /// Takes back what it tells of.
        let undo: (() async -> Void)?
    }

    private(set) var current: Notice?
    @ObservationIgnored private var going: Task<Void, Never>?
    @ObservationIgnored private let time: Duration

    init(time: Duration = .seconds(5)) { self.time = time }

    func tell(_ text: String, undo: (() async -> Void)? = nil) {
        current = Notice(text: text, undo: undo)
        UIAccessibility.post(notification: .announcement, argument: text)
        going?.cancel()
        going = Task { [weak self, time] in
            try? await Task.sleep(for: time)
            if !Task.isCancelled { self?.current = nil }
        }
    }

    func undo() async {
        let undo = current?.undo
        going?.cancel()
        current = nil
        await undo?()
    }
}

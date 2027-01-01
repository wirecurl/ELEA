/// Reads something each time it may have changed: once more if that is asked for while it reads, not once for each time.
final class Rereading {
    private let read: () async -> Void
    private var last: Task<Void, Never>?
    /// The last one, as long as it has not begun.
    private var next: Task<Void, Never>?

    init(_ read: @escaping () async -> Void) { self.read = read }

    /// Returns once it was read as it is now or later.
    func again() async {
        let reading = next ?? follow(last)
        (next, last) = (reading, reading)
        await reading.value
    }

    private func follow(_ before: Task<Void, Never>?) -> Task<Void, Never> {
        Task {
            await before?.value
            next = nil
            await read()
        }
    }
}

/// Reads something each time it may have changed: once more if that is asked for while it reads, not once for each time.
final class Rereading {
    private let read: () async -> Void
    private var isStale = false
    private var isReading = false

    init(_ read: @escaping () async -> Void) { self.read = read }

    /// Returns once what was asked for is read, unless it was being read already.
    func again() async {
        isStale = true
        guard !isReading else { return }
        isReading = true
        defer { isReading = false }
        while isStale {
            isStale = false
            await read()
        }
    }
}

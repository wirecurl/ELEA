import Foundation
import Network

/// Devices around the phone, which iOS lets an app reach only once the person said so.
enum LocalNetwork {
    /// Whether the person said no, and `server` is one of those devices. A
    /// request just fails as if there were no network; only a connection of
    /// `Network` is told why.
    static func isDenied(to server: URL) async -> Bool {
        guard let host = server.host(), let port = UInt16(exactly: server.port ?? (server.scheme == "http" ? 80 : 443)),
            let port = NWEndpoint.Port(rawValue: port)
        else { return false }
        let connection = NWConnection(host: NWEndpoint.Host(host), port: port, using: .tcp)
        let (answers, answered) = AsyncStream.makeStream(of: Bool.self)
        connection.stateUpdateHandler = { [weak connection] state in
            switch state {
            case .setup, .preparing: break
            case .waiting, .failed: answered.yield(connection?.currentPath?.unsatisfiedReason == .localNetworkDenied)
            case .ready, .cancelled: answered.yield(false)
            @unknown default: answered.yield(false)
            }
        }
        connection.start(queue: .global())
        let limit = Task {
            try await Task.sleep(for: .seconds(3))
            connection.cancel()
        }
        defer {
            limit.cancel()
            connection.cancel()
        }
        for await answer in answers { return answer }
        return false
    }
}

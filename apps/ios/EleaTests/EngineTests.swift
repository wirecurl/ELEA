import EleaEngine
import Foundation
import Testing

@testable import Elea

/// The library in Rust itself, as far as it goes without a server.
struct EngineTests {
    private final class Deaf: Listener {
        func heard(event: Event) {}
    }

    @Test func `opens on empty folders and tells problems apart`() throws {
        let folder = URL.temporaryDirectory.appending(path: UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: folder) }
        let engine = try Engine.open(
            data: folder.appending(path: "data").path(),
            cache: folder.appending(path: "cache").path(),
            vault: KeychainVault(service: "elea.tests." + UUID().uuidString),
            listener: Deaf()
        )
        #expect(engine.account() == nil)
        #expect(try engine.photos(scope: .library).isEmpty)
        #expect(throws: Problem.AddressPlainHttp) { try engine.checkServer(server: "http://photos.example.com") }
        #expect(throws: Problem.UnreachableNearby) { try engine.checkServer(server: "http://127.0.0.1:9") }
    }
}

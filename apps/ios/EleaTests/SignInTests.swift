import EleaEngine
import Foundation
import Testing

@testable import Elea

@MainActor
struct SignInTests {
    private func started(_ engine: FakeEngine) async -> Session {
        let session = Session(device: "iPhone") { engine.opened(for: $0) }
        await session.start()
        return session
    }

    @Test func `takes an address only once somebody can sign in there`() async {
        let engine = FakeEngine(.init(problem: .NotElea))
        let signIn = SignIn(session: await started(engine), server: nil)
        await signIn.choose(server: " photos.example.com ")
        #expect(signIn.server == nil)
        #expect(signIn.failure == .problem(.NotElea))
        signIn.forgetFailure()
        #expect(signIn.failure == nil)

        engine.change { $0.problem = nil }
        await signIn.choose(server: " photos.example.com ")
        #expect(signIn.server == "photos.example.com")
        signIn.changeServer()
        #expect(signIn.server == nil)
    }

    @Test(arguments: [true, false])
    func `says so when iOS keeps it from the local network`(isDenied: Bool) async {
        let engine = FakeEngine(.init(problem: .UnreachableNearby))
        var asked: [String] = []
        let signIn = SignIn(session: await started(engine), server: nil) {
            asked.append($0.absoluteString)
            return isDenied
        }
        await signIn.choose(server: "nas.local")
        await signIn.choose(server: "http://192.168.1.5:8470")
        #expect(asked == ["https://nas.local", "http://192.168.1.5:8470"])
        #expect(signIn.failure == (isDenied ? .localNetworkDenied : .problem(.UnreachableNearby)))
    }

    @Test func `nothing is asked of iOS about a server elsewhere`() async {
        let engine = FakeEngine(.init(problem: .Unreachable))
        let signIn = SignIn(session: await started(engine), server: nil) { _ in
            Issue.record("asked")
            return true
        }
        await signIn.choose(server: "photos.example.com")
        #expect(signIn.failure == .problem(.Unreachable))
    }

    @Test func `signs in with the browser`() async {
        let engine = FakeEngine()
        let session = await started(engine)
        let signIn = SignIn(session: session, server: "https://photos.example.com/")
        await signIn.signInWithBrowser()
        #expect(session.state == .signedIn(FakeEngine.anna))
        #expect(!signIn.isInBrowser && !signIn.isBusy)
    }

    /// An address that is none does not open, as if the person had closed the page.
    @Test func `closing the page ends the sign-in without a word`() async {
        let engine = FakeEngine(.init(page: ""))
        let session = await started(engine)
        let signIn = SignIn(session: session, server: "https://photos.example.com/")
        await signIn.signInWithBrowser()
        #expect(session.state == .signedOut)
        #expect(signIn.failure == nil)
        #expect(!signIn.isInBrowser)
    }
}

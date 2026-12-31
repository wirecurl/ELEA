import EleaEngine
import Foundation
import Observation

/// A sign-in as far as it has come.
@Observable
final class SignIn {
    enum Failure: Equatable {
        case problem(Problem)
        /// iOS keeps the app from the server, because the person said so once.
        case localNetworkDenied

        var message: String {
            switch self {
            case .problem(let problem): problem.message
            case .localNetworkDenied: String(localized: .problemLocalNetwork(Product.name))
            }
        }
    }

    /// The address of a server somebody can sign in at, once one was found.
    private(set) var server: String?
    private(set) var isBusy = false
    private(set) var isInBrowser = false
    private(set) var failure: Failure?

    @ObservationIgnored private let session: Session
    @ObservationIgnored private let isDenied: (URL) async -> Bool

    /// Begins at the `server` of an account that signs in again.
    init(session: Session, server: String?, isDenied: @escaping (URL) async -> Bool = LocalNetwork.isDenied) {
        self.session = session
        self.server = server
        self.isDenied = isDenied
    }

    func choose(server address: String) async {
        let address = address.trimmingCharacters(in: .whitespacesAndNewlines)
        await attempt(at: address) { () throws(Problem) in
            try await session.check(server: address)
            server = address
        }
    }

    func changeServer() {
        server = nil
        failure = nil
    }

    func signIn(username: String, password: String) async {
        guard let server else { return }
        await attempt(at: server) { () throws(Problem) in
            try await session.signIn(server: server, username: username, password: password)
        }
    }

    func signInWithBrowser() async {
        guard let server, !isBusy else { return }
        var isDismissed = false
        let page = SignInPage { [session] in
            isDismissed = true
            session.cancelBrowserSignIn()
        }
        isInBrowser = true
        await attempt(at: server) { () throws(Problem) in try await session.signIn(server: server, with: page) }
        page.close()
        isInBrowser = false
        // Who closed the page knows that they did.
        if isDismissed, failure == .problem(.Cancelled) { failure = nil }
    }

    /// The person changes what they wrote.
    func forgetFailure() {
        failure = nil
    }

    private func attempt(at server: String, _ work: () async throws(Problem) -> Void) async {
        if isBusy { return }
        isBusy = true
        failure = nil
        do throws(Problem) {
            try await work()
        } catch {
            failure = await isDenied(error, server) ? .localNetworkDenied : .problem(error)
        }
        isBusy = false
    }

    private func isDenied(_ problem: Problem, _ server: String) async -> Bool {
        guard problem == .UnreachableNearby, let url = URL(string: server.contains("://") ? server : "https://" + server) else {
            return false
        }
        return await isDenied(url)
    }
}

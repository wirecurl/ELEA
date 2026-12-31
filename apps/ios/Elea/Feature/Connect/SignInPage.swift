import AuthenticationServices
import EleaEngine
import UIKit

/// The server's page to sign in on, in a browser over the app: in another app's window this one would be paused, and
/// could not hear the answer.
@MainActor
final class SignInPage: NSObject, Browser {
    private let onDismiss: () -> Void
    private var window: ASWebAuthenticationSession?

    /// `onDismiss` is called when the person closes the page.
    init(onDismiss: @escaping () -> Void) { self.onDismiss = onDismiss }

    nonisolated func show(page: String) {
        Task { @MainActor in present(page) }
    }

    func close() {
        let window = window
        self.window = nil
        window?.cancel()
    }

    private func present(_ page: String) {
        guard let url = URL(string: page) else { return onDismiss() }
        // Without a scheme to come back by: the server leads the page to the engine, which waits for it.
        let window = ASWebAuthenticationSession(url: url, callbackURLScheme: nil) { @Sendable [weak self] _, _ in
            Task { @MainActor in self?.ended() }
        }
        window.presentationContextProvider = self
        self.window = window
        if !window.start() { ended() }
    }

    private func ended() {
        if window == nil { return }
        window = nil
        onDismiss()
    }
}

extension SignInPage: ASWebAuthenticationPresentationContextProviding {
    func presentationAnchor(for session: ASWebAuthenticationSession) -> ASPresentationAnchor {
        let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
        guard let scene = scenes.first(where: { $0.activationState == .foregroundActive }) ?? scenes.first else {
            preconditionFailure("only a page that is on the screen asks for this one")
        }
        return scene.keyWindow ?? ASPresentationAnchor(windowScene: scene)
    }
}

import EleaEngine
import SwiftUI

/// What the app shows first: who is it, or their photos.
struct RootScreen: View {
    let session: Session
    let backup: Backup
    let preferences: Preferences

    var body: some View {
        Group {
            switch session.state {
            // Opening the library takes less than the start of the app; a spinner would only flash.
            case .starting: Color.clear
            case .broken(let problem): BrokenScreen(session: session, problem: problem)
            case .signedOut: SignInScreen(session: session, expired: nil).id("signed out")
            case .expired(let account): SignInScreen(session: session, expired: account).id("expired")
            case .signedIn(let account):
                MainScreen(session: session, backup: backup, account: account, preferences: preferences)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Palette.page.ignoresSafeArea())
        .tint(Palette.accent)
        .background(WindowStyle(style: preferences.theme.style))
    }
}

/// Gives the whole window the theme, which SwiftUI would keep from what UIKit presents, and from the sheets over that.
private struct WindowStyle: UIViewRepresentable {
    let style: UIUserInterfaceStyle

    func makeUIView(context: Context) -> Probe { Probe() }
    func updateUIView(_ probe: Probe, context: Context) { probe.style = style }

    final class Probe: UIView {
        var style = UIUserInterfaceStyle.unspecified { didSet { window?.overrideUserInterfaceStyle = style } }

        override func didMoveToWindow() {
            super.didMoveToWindow()
            window?.overrideUserInterfaceStyle = style
        }
    }
}

private struct BrokenScreen: View {
    let session: Session
    let problem: Problem

    var body: some View {
        ConnectPage {
            Heading(title: Text(.brokenTitle), text: Text(verbatim: problem.message))
            ActionButton(title: .retry) { Task { await session.start() } }
        }
    }
}

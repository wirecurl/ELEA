import EleaEngine
import SwiftUI

struct SettingsScreen: View {
    let session: Session
    let account: Account
    @Bindable var preferences: Preferences

    var body: some View {
        CardPage(title: Text(.settings)) {
            CardSection(title: Text(.account)) {
                FactRow(icon: .lucideUserRound, title: Text(verbatim: account.name), detail: Text(verbatim: account.username))
                FactRow(icon: .lucideServer, title: Text(.server), detail: Text(verbatim: serverName(account.server)))
            }
            CardSection(title: Text(verbatim: Product.name)) {
                ChoiceRow(
                    icon: .lucideSunMoon,
                    title: Text(.theme),
                    options: Preferences.Theme.allCases.map { (value: $0, label: Text($0.name)) },
                    chosen: $preferences.theme
                )
                FactRow(icon: .lucideInfo, title: Text(.version), detail: Text(verbatim: Product.version))
            }
            CardSection(title: Text(.thisDevice)) { SignOutRow(session: session, account: account) }
        }
    }
}

private struct SignOutRow: View {
    let session: Session
    let account: Account
    @State private var leaving = Leaving()

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Button {
                Task { await leaving.ask(session) }
            } label: {
                HStack(spacing: 12) {
                    RowText(icon: .lucideLogOut, title: Text(.signOut), color: Palette.error)
                    if leaving.isBusy { ProgressView().tint(Palette.secondaryText) }
                }
                .cardRow()
            }
            .buttonStyle(PressedRowStyle())
            .allowsHitTesting(!leaving.isBusy)
            if let problem = leaving.problem {
                ProblemText(String(localized: .signOutFailed) + " " + problem.message).padding(.horizontal, 16).padding(.bottom, 12)
            }
        }
        .alert(Text(.signOutTitle), isPresented: $leaving.isAsking) {
            Button(role: .destructive) {
                Task { await leaving.leave(session) }
            } label: {
                Text(.signOut)
            }
            Button(role: .cancel) {
            } label: {
                Text(.cancel)
            }
        } message: {
            if leaving.unsent > 0 {
                Text(verbatim: question + "\n\n" + String(localized: .signOutUnsent(leaving.unsent)))
            } else {
                Text(verbatim: question)
            }
        }
    }

    private var question: String { String(localized: .signOutText(serverName(account.server))) }
}

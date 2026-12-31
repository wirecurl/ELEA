import EleaEngine
import SwiftUI

/// From the address of the server to an account; for an `expired` one straight to signing in to it again.
struct SignInScreen: View {
    let session: Session
    let expired: Account?
    @State private var signIn: SignIn

    init(session: Session, expired: Account?) {
        self.session = session
        self.expired = expired
        _signIn = State(initialValue: SignIn(session: session, server: expired?.server))
    }

    var body: some View {
        ConnectPage {
            if let server = signIn.server {
                CredentialsForm(session: session, signIn: signIn, server: server, expired: expired)
            } else {
                ServerForm(signIn: signIn)
            }
        }
    }
}

private struct ServerForm: View {
    let signIn: SignIn
    @State private var address = ""
    @FocusState private var isWriting: Bool

    var body: some View {
        Heading(title: Text(.serverTitle(Product.name)), text: Text(.serverText))
        FormField(label: .serverAddress, problem: signIn.failure?.message) {
            TextField(text: $address, prompt: Text(verbatim: "photos.example.com")) { Text(.serverAddress) }
                .accessibilityLabel(Text(.serverAddress))
                .keyboardType(.URL)
                .textContentType(.URL)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .submitLabel(.go)
                .focused($isWriting)
                .onSubmit(submit)
                .padding(.trailing, 16)
        }
        .onChange(of: address) { signIn.forgetFailure() }
        ActionButton(title: .next, isBusy: signIn.isBusy, action: submit).padding(.top, 16)
        SettingsButton(failure: signIn.failure)
    }

    private func submit() {
        Task {
            await signIn.choose(server: address)
            // To be put right at once.
            if case .problem = signIn.failure { isWriting = true }
        }
    }
}

private struct CredentialsForm: View {
    private enum Field {
        case username, password
    }

    /// The label would else stand in the empty field as well.
    private static let noPrompt = Text(verbatim: "")

    let session: Session
    let signIn: SignIn
    let server: String
    let expired: Account?

    @State private var username: String
    @State private var password = ""
    @State private var isPasswordShown = false
    @FocusState private var focus: Field?

    init(session: Session, signIn: SignIn, server: String, expired: Account?) {
        self.session = session
        self.signIn = signIn
        self.server = server
        self.expired = expired
        _username = State(initialValue: expired?.username ?? "")
    }

    private var isComplete: Bool { !username.allSatisfy(\.isWhitespace) && !password.isEmpty }

    var body: some View {
        if expired != nil {
            Heading(title: Text(.signInAgain), text: Text(.signInAgainText(serverName(server))))
        } else {
            Heading(title: Text(.signIn), text: Text(verbatim: serverName(server)))
        }
        VStack(spacing: 16) {
            FormField(label: .username) {
                TextField(text: $username, prompt: Self.noPrompt) { Text(.username) }
                    .accessibilityLabel(Text(.username))
                    .textContentType(.username)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .submitLabel(.next)
                    .focused($focus, equals: .username)
                    .onSubmit { focus = .password }
                    .padding(.trailing, 16)
            }
            FormField(label: .password) {
                passwordField
                    .textContentType(.password)
                    .submitLabel(.go)
                    .focused($focus, equals: .password)
                    .onSubmit(submit)
                revealButton
            }
            if let failure = signIn.failure { ProblemText(failure.message) }
            ActionButton(title: .signIn, isBusy: signIn.isBusy && !signIn.isInBrowser, action: submit)
                .disabled(!isComplete || signIn.isInBrowser)
            SettingsButton(failure: signIn.failure)
        }
        .onChange(of: [username, password]) { signIn.forgetFailure() }
        VStack(spacing: 4) {
            QuietButton(title: .signInBrowser) { Task { await signIn.signInWithBrowser() } }
            Text(.signInBrowserText)
                .type(.bodySmall)
                .foregroundStyle(Palette.secondaryText)
                .multilineTextAlignment(.center)
                .padding(.bottom, 8)
            if let expired {
                ForgetButton(session: session, account: expired)
            } else {
                QuietButton(title: .changeServer) { signIn.changeServer() }
            }
        }
        .disabled(signIn.isBusy)
        .padding(.top, 12)
    }

    @ViewBuilder
    private var passwordField: some View {
        if isPasswordShown {
            TextField(text: $password, prompt: Self.noPrompt) { Text(.password) }
                .accessibilityLabel(Text(.password))
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
        } else {
            SecureField(text: $password, prompt: Self.noPrompt) { Text(.password) }.accessibilityLabel(Text(.password))
        }
    }

    private var revealButton: some View {
        Button {
            // The other field takes over from this one, and with it the keyboard.
            let isWriting = focus == .password
            isPasswordShown.toggle()
            if isWriting { focus = .password }
        } label: {
            Lucide(isPasswordShown ? .lucideEyeOff : .lucideEye)
                .foregroundStyle(Palette.secondaryText)
                .frame(width: 52, height: 52)
                .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(Text(isPasswordShown ? .hidePassword : .showPassword))
    }

    private func submit() {
        guard isComplete else { return }
        Task {
            await signIn.signIn(username: username, password: password)
            if signIn.failure == .problem(.WrongCredentials) { focus = .password }
        }
    }
}

/// Leads to where the person can let the app reach their local network again.
private struct SettingsButton: View {
    let failure: SignIn.Failure?
    @Environment(\.openURL) private var openURL

    var body: some View {
        if failure == .localNetworkDenied, let settings = URL(string: UIApplication.openSettingsURLString) {
            QuietButton(title: .openSettings) { openURL(settings) }.padding(.top, 8)
        }
    }
}

/// Without signing in again, the account can only be removed.
private struct ForgetButton: View {
    let session: Session
    let account: Account
    @State private var leaving = Leaving()

    var body: some View {
        QuietButton(title: .forget) { Task { await leaving.ask(session) } }
            .alert(Text(.forgetTitle), isPresented: $leaving.isAsking) {
                Button(role: .destructive) {
                    Task { await leaving.leave(session) }
                } label: {
                    Text(.forgetConfirm)
                }
                Button(role: .cancel) {
                } label: {
                    Text(.cancel)
                }
            } message: {
                if leaving.unsent > 0 {
                    Text(verbatim: String(localized: .forgetText(account.name)) + "\n\n" + String(localized: .forgetUnsent(leaving.unsent)))
                } else {
                    Text(.forgetText(account.name))
                }
            }
        if let problem = leaving.problem { ProblemText(problem.message) }
    }
}

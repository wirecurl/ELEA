import SwiftUI

@main
struct EleaApp: App {
    @UIApplicationDelegateAdaptor private var delegate: AppDelegate
    @State private var session: Session
    @State private var backup: Backup
    @State private var preferences = Preferences()
    @Environment(\.scenePhase) private var scenePhase

    init() {
        let session = Session()
        let backup = Backup(session: session)
        _session = State(initialValue: session)
        _backup = State(initialValue: backup)
        BackgroundBackup.register(backup, session)
        Task { await backup.follow() }
    }

    var body: some Scene {
        WindowGroup {
            RootScreen(session: session, backup: backup, preferences: preferences)
                .task { await session.start() }
        }
        .onChange(of: scenePhase) { _, phase in
            switch phase {
            // While the app was away nothing told it of changes.
            case .active:
                session.refresh()
                backup.wake()
            case .background: BackgroundBackup.leave(backup)
            default: break
            }
        }
        .backgroundTask(.appRefresh(BackgroundBackup.refresh)) { await inBackground(hear: false) }
        .backgroundTask(.urlSession(SystemSender.identifier)) { await inBackground(hear: true) }
    }

    private func inBackground(hear: Bool) async {
        await session.start()
        await backup.finish(hear: hear)
        BackgroundBackup.schedule(backup)
    }
}

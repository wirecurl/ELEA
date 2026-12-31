import BackgroundTasks
import SwiftUI
import UIKit

/// When the system may wake the app for the backup.
enum BackgroundBackup {
    private static let prefix = Bundle.main.bundleIdentifier ?? "elea"
    /// For a moment now and then, as the system sees fit by how the phone is used.
    static let refresh = prefix + ".backup.refresh"
    /// For minutes, while the phone charges and nobody uses it.
    static let charging = prefix + ".backup.charging"

    /// Has to happen before the app has started.
    static func register(_ backup: Backup, _ session: Session) {
        BGTaskScheduler.shared.register(forTaskWithIdentifier: charging, using: .main) { task in
            MainActor.assumeIsolated {
                let work = Task {
                    await session.start()
                    await backup.finish()
                    schedule(backup)
                    task.setTaskCompleted(success: !Task.isCancelled)
                }
                task.expirationHandler = { work.cancel() }
            }
        }
    }

    /// Asks to be woken again; the system keeps one request of each kind.
    static func schedule(_ backup: Backup) {
        let scheduler = BGTaskScheduler.shared
        guard backup.settings != nil else {
            scheduler.cancelAllTaskRequests()
            return
        }
        let next = BGAppRefreshTaskRequest(identifier: refresh)
        next.earliestBeginDate = .now.addingTimeInterval(60 * 60)
        try? scheduler.submit(next)
        guard backup.isLeftForCharger else {
            scheduler.cancel(taskRequestWithIdentifier: charging)
            return
        }
        let long = BGProcessingTaskRequest(identifier: charging)
        long.requiresExternalPower = true
        long.requiresNetworkConnectivity = true
        try? scheduler.submit(long)
    }

    /// Lets the run under way hand over what it has read when the person leaves the app.
    static func leave(_ backup: Backup) {
        schedule(backup)
        guard backup.isBusy else { return }
        let pass = Pass()
        let work = Task {
            await backup.finish()
            schedule(backup)
            pass.end()
        }
        pass.begin {
            work.cancel()
            pass.end()
        }
    }
}

/// The time the system gives an app that was left; it ends an app that keeps it for too long.
private final class Pass {
    private var id = UIBackgroundTaskIdentifier.invalid

    func begin(onEnd: @escaping @MainActor @Sendable () -> Void) {
        id = UIApplication.shared.beginBackgroundTask(withName: "backup", expirationHandler: onEnd)
    }

    func end() {
        UIApplication.shared.endBackgroundTask(id)
        id = .invalid
    }
}

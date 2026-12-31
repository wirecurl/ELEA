import EleaEngine
import SwiftUI

enum LibraryRoute: Hashable {
    case settings
    case backup
    case leftOut
}

/// What there is beside the photos, albums and the search.
struct LibraryScreen: View {
    let session: Session
    let backup: Backup
    let account: Account
    let preferences: Preferences
    @Binding var route: [LibraryRoute]
    let returns: Int

    var body: some View {
        NavigationStack(path: $route) {
            TitlePage(title: .library, returns: returns) {
                VStack(spacing: 24) {
                    Segments {
                        LinkRow(icon: .lucideUserRound, title: Text(verbatim: account.name), detail: Text(.accountAndSettings)) {
                            route.append(.settings)
                        }
                        LinkRow(icon: .lucideCloudUpload, title: Text(.backup), detail: Text(backup.headline)) {
                            route.append(.backup)
                        }
                    }
                    Unbuilt(icon: .lucideLayers)
                }
            }
            .navigationTitle(Text(.library))
            .navigationDestination(for: LibraryRoute.self) { route in
                switch route {
                case .settings: SettingsScreen(session: session, account: account, preferences: preferences)
                case .backup: BackupScreen(backup: backup) { self.route.append(.leftOut) }
                case .leftOut: LeftOutScreen(backup: backup)
                }
            }
        }
    }
}

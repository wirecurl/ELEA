import EleaEngine
import SwiftUI

enum LibraryRoute: Hashable {
    case settings
}

/// What there is beside the photos, albums and the search.
struct LibraryScreen: View {
    let session: Session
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
                    }
                    Unbuilt(icon: .lucideLayers)
                }
            }
            .navigationTitle(Text(.library))
            .navigationDestination(for: LibraryRoute.self) { route in
                switch route {
                case .settings: SettingsScreen(session: session, account: account, preferences: preferences)
                }
            }
        }
    }
}

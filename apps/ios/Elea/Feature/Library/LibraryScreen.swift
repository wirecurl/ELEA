import EleaEngine
import SwiftUI

enum LibraryRoute: Hashable {
    case settings
    case backup
    case leftOut
    case people
    case peopleReview
    case person(String)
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
                    Segments {
                        LinkRow(icon: .lucideUsersRound, title: Text(.people)) { route.append(.people) }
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
                case .people:
                    PeopleScreen(session: session) {
                        self.route.append(.person($0))
                    } onReview: {
                        self.route.append(.peopleReview)
                    }
                case .peopleReview: PeopleReviewScreen(session: session) { self.route.append(.person($0)) }
                case .person(let id): PersonScreen(id: id, session: session)
                }
            }
        }
    }
}

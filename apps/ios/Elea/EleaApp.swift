import SwiftUI

@main
struct EleaApp: App {
    @State private var session = Session()
    @State private var preferences = Preferences()
    @Environment(\.scenePhase) private var scenePhase

    var body: some Scene {
        WindowGroup {
            RootScreen(session: session, preferences: preferences)
                .task { await session.start() }
        }
        .onChange(of: scenePhase) { _, phase in
            // While the app was away nothing told it of changes.
            if phase == .active { session.refresh() }
        }
    }
}

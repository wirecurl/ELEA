import EleaEngine
import SwiftUI

/// The app of who is signed in: a page per tab and the bar that floats over them.
struct MainScreen: View {
    let session: Session
    let backup: Backup
    let account: Account
    let preferences: Preferences

    @State private var tab = AppTab.photos
    @State private var selection = Selection()
    @State private var selectionOfFound = Selection()
    @State private var albumRoute: [String] = []
    @State private var libraryRoute: [LibraryRoute] = []
    /// Counts taps on the tab that is already open: they lead back to the top of its page.
    @State private var returns: [AppTab: Int] = [:]
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    private var showsBar: Bool {
        switch tab {
        case .photos: !selection.isActive
        case .search: !selectionOfFound.isActive
        case .albums: albumRoute.isEmpty
        case .library: libraryRoute.isEmpty
        }
    }

    var body: some View {
        GeometryReader { window in
            let insets = window.safeAreaInsets
            let floatingOffset = max(insets.bottom - 12, 16) - insets.bottom
            pages
                .environment(\.floatingOffset, floatingOffset)
                .environment(\.statusBarHeight, insets.top)
                .overlay(alignment: .bottom) {
                    if showsBar {
                        FloatingBar(selected: tab, onSelect: select)
                            .padding(.bottom, floatingOffset)
                            .transition(reduceMotion ? .opacity : .opacity.combined(with: .offset(y: 40)))
                    }
                }
                .overlay(alignment: .bottom) {
                    NoticePill(notices: session.notices).padding(.bottom, floatingOffset + FloatingBar.height + 12)
                }
        }
        // The bar stays where it is under the keyboard; the pages make room for it themselves.
        .ignoresSafeArea(.keyboard)
        .animation(reduceMotion ? nil : .smooth(duration: 0.3), value: showsBar)
    }

    /// The system's tab view holds the pages, so each keeps its state; its bar gives way to the app's own.
    private var pages: some View {
        TabView(selection: $tab) {
            ForEach(AppTab.allCases, id: \.self) { tab in
                Tab(value: tab) {
                    page(tab).toolbarVisibility(.hidden, for: .tabBar)
                }
            }
        }
    }

    @ViewBuilder
    private func page(_ tab: AppTab) -> some View {
        let returns = returns[tab, default: 0]
        switch tab {
        case .photos: PhotosScreen(session: session, selection: selection, returns: returns)
        case .albums: AlbumsScreen(session: session, route: $albumRoute, returns: returns)
        case .search: SearchScreen(session: session, selection: selectionOfFound, returns: returns)
        case .library:
            LibraryScreen(
                session: session,
                backup: backup,
                account: account,
                preferences: preferences,
                route: $libraryRoute,
                returns: returns
            )
        }
    }

    private func select(_ new: AppTab) {
        if new == tab { returns[new, default: 0] += 1 } else { tab = new }
    }
}

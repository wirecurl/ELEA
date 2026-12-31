import SwiftUI

/// A page of the other apps that this one has yet to get.
struct UnbuiltScreen: View {
    let tab: AppTab
    let returns: Int

    var body: some View {
        TitlePage(title: tab.title, returns: returns) { Unbuilt(icon: tab.icon) }
    }
}

struct Unbuilt: View {
    let icon: ImageResource

    var body: some View {
        EmptyState(icon: icon, title: .unbuiltTitle, text: .unbuiltText(Product.name)).padding(.top, 48)
    }
}

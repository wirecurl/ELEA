import SwiftUI

/// In place of what the other apps have and this one has yet to get.
struct Unbuilt: View {
    let icon: ImageResource

    var body: some View {
        EmptyState(icon: icon, title: .unbuiltTitle, text: .unbuiltText(Product.name)).padding(.top, 48)
    }
}

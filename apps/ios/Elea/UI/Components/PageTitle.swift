import SwiftUI

extension View {
    /// Names a page opened from another: in the bar in the app's own letters, which the system's title cannot be given,
    /// and to VoiceOver and the menu of the back button as that title. While the page itself begins with the same words,
    /// `isShown` is false.
    func pageTitle(_ title: Text, isShown: Bool = true) -> some View {
        pageTitle(title, isShown: isShown) { title }
    }

    /// The same, where the bar shows the words in another way than they are spoken.
    func pageTitle(_ title: Text, isShown: Bool = true, @ViewBuilder label: () -> some View) -> some View {
        let label = label()
        return navigationTitle(title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .principal) {
                    label
                        .type(.titleMedium, weight: .semibold)
                        .foregroundStyle(Palette.text)
                        .lineLimit(1)
                        // As the system's own, which stop growing with the bar.
                        .dynamicTypeSize(...DynamicTypeSize.xxLarge)
                        .accessibilityAddTraits(.isHeader)
                        .opacity(isShown ? 1 : 0)
                        .accessibilityHidden(!isShown)
                }
            }
    }
}

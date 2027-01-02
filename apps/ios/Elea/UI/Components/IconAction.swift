import SwiftUI

/// Something that can be done, as an icon with a name for VoiceOver.
struct IconAction: View {
    let icon: ImageResource
    let name: LocalizedStringResource
    /// What it switches is on.
    var isOn = false
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Lucide(icon)
                .foregroundStyle(isOn ? Palette.inverseText : Palette.text)
                .frame(width: 46, height: 46)
                // As the open tab, which shows on the glass over any photo.
                .background { if isOn { Circle().fill(Palette.text).padding(4) } }
                .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .iconName(name, icon)
        .accessibilityAddTraits(isOn ? .isSelected : [])
    }
}

/// Several things that can be done, behind one icon.
struct IconMenu<Content: View>: View {
    let icon: ImageResource
    let name: LocalizedStringResource
    @ViewBuilder let content: Content

    var body: some View {
        Menu {
            content
        } label: {
            Lucide(icon).foregroundStyle(Palette.text).frame(width: 46, height: 46).contentShape(.rect)
        }
        .buttonStyle(.plain)
        .tint(Palette.text)
        .iconName(name, icon)
    }
}

/// An entry of a menu.
struct MenuAction: View {
    let icon: ImageResource
    let name: LocalizedStringResource
    var role: ButtonRole?
    let action: () -> Void

    var body: some View {
        Button(role: role, action: action) {
            Label {
                Text(name)
            } icon: {
                Image(icon)
            }
        }
    }
}

extension View {
    fileprivate func iconName(_ name: LocalizedStringResource, _ icon: ImageResource) -> some View {
        accessibilityLabel(Text(name)).accessibilityShowsLargeContentViewer {
            Image(icon)
            Text(name)
        }
        // Its place does not grow, so as in the system's own bars what is held shows in large.
        .dynamicTypeSize(...DynamicTypeSize.xLarge)
    }

    /// Icons as a pill of glass that floats over the content.
    func floatingActions(padding: CGFloat = 6) -> some View {
        self.padding(padding)
            .glassEffect(.regular.interactive(), in: .capsule)
            // As the system's own bars: they keep their size and show what is held in large.
            .dynamicTypeSize(...DynamicTypeSize.xLarge)
    }
}

/// Something that can be done, as an icon in the bar of the system.
struct BarAction: View {
    let icon: ImageResource
    let name: LocalizedStringResource
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Label {
                Text(name)
            } icon: {
                Lucide(icon)
            }
        }
        .tint(Palette.text)
    }
}

/// Several things that can be done, behind one icon in the bar of the system, which gives it its shape.
struct BarMenu<Content: View>: View {
    let icon: ImageResource
    let name: LocalizedStringResource
    @ViewBuilder let content: Content

    var body: some View {
        Menu {
            content
        } label: {
            Label {
                Text(name)
            } icon: {
                Lucide(icon)
            }
        }
        .tint(Palette.text)
    }
}

import EleaEngine
import SwiftUI

/// What a finger paints with in the chosen shape of a mask.
struct BrushControls: View {
    let masking: Masking
    let line: AmountSlider.Line

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            // As high before the first stroke as after it, so that the photo stays where it is.
            Group {
                if masking.alone == nil {
                    told(masking.mask == nil ? .editBrushAbout : .editShapeBrushAbout)
                } else {
                    ScrollView(.horizontal) {
                        HStack(spacing: 8) {
                            way(.editBrushPaint, .lucideBrush, erases: false)
                            way(.editBrushErase, .lucideEraser, erases: true)
                        }
                    }
                    .scrollIndicators(.hidden)
                    .scrollBounceBehavior(.basedOnSize, axes: .horizontal)
                }
            }
            .frame(minHeight: 44)
            .fixedSize(horizontal: false, vertical: true)
            AmountSlider(grip: masking.size, line: line)
            AmountSlider(grip: masking.softness, line: line)
            if !masking.takesStroke {
                told(.editBrushFull).fixedSize(horizontal: false, vertical: true).padding(.vertical, 8)
                    .onAppear { AccessibilityNotification.Announcement(String(localized: .editBrushFull)).post() }
            }
        }
        .padding(.horizontal, Metrics.titleMargin)
    }

    private func way(_ name: LocalizedStringResource, _ icon: ImageResource, erases: Bool) -> some View {
        Chip(icon: icon, text: Text(name), isSet: masking.brush.erases == erases) { masking.erase(erases) }
    }

    private func told(_ text: LocalizedStringResource) -> some View {
        Text(text).type(.bodyMedium).foregroundStyle(Palette.secondaryText)
    }
}

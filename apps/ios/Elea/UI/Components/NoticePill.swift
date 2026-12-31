import SwiftUI

/// What `notices` has to tell, and the way to take it back.
struct NoticePill: View {
    let notices: Notices
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        ZStack {
            if let notice = notices.current {
                HStack(spacing: 12) {
                    Text(verbatim: notice.text).type(.bodyMedium).foregroundStyle(Palette.text)
                    if notice.undo != nil {
                        Button {
                            Task { await notices.undo() }
                        } label: {
                            Text(.undo).type(.labelLarge).foregroundStyle(Palette.accent).frame(minHeight: 44).contentShape(.rect)
                        }
                        .buttonStyle(.plain)
                    }
                }
                .padding(.horizontal, 18)
                .padding(.vertical, notice.undo == nil ? 12 : 1)
                .glassEffect(.regular, in: .rect(cornerRadius: 23))
                .padding(.horizontal, Metrics.pageMargin)
                .transition(reduceMotion ? .opacity : .opacity.combined(with: .offset(y: 20)))
            }
        }
        .animation(reduceMotion ? nil : .smooth(duration: 0.25), value: notices.current?.text)
    }
}

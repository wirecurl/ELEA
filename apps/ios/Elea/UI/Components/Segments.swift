import SwiftUI

/// Lists are stacks of segments with small gaps: the first and last are
/// rounded on the outside, the ones between barely.
nonisolated struct SegmentShape: Shape {
    static let outer: CGFloat = 24
    static let inner: CGFloat = 6

    let isFirst: Bool
    let isLast: Bool

    func path(in rect: CGRect) -> Path {
        let top = isFirst ? Self.outer : Self.inner
        let bottom = isLast ? Self.outer : Self.inner
        return UnevenRoundedRectangle(
            topLeadingRadius: top,
            bottomLeadingRadius: bottom,
            bottomTrailingRadius: bottom,
            topTrailingRadius: top,
            style: .continuous
        ).path(in: rect)
    }
}

/// Rows as the segments of one card.
struct Segments<Content: View>: View {
    @ViewBuilder let content: Content

    var body: some View {
        Group(subviews: content) { rows in
            VStack(spacing: Metrics.segmentGap) {
                ForEach(rows) { row in
                    row.background(Palette.card).clipShape(SegmentShape(isFirst: row.id == rows.first?.id, isLast: row.id == rows.last?.id))
                }
            }
        }
    }
}

/// The same for as many rows as there may be: only those on the screen are made.
struct LazySegments<Item, ID: Hashable, Row: View>: View {
    let items: [Item]
    let id: KeyPath<Item, ID>
    @ViewBuilder let row: (Item) -> Row

    var body: some View {
        LazyVStack(spacing: Metrics.segmentGap) {
            ForEach(items, id: id) { item in
                let place = item[keyPath: id]
                row(item)
                    .background(Palette.card)
                    .clipShape(SegmentShape(isFirst: place == items.first?[keyPath: id], isLast: place == items.last?[keyPath: id]))
            }
        }
    }
}

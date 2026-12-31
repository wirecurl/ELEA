import UIKit

/// Puts the photos of a collection view, a section per month, where a `GridLayout` has them.
final class TimelineLayout: UICollectionViewLayout {
    let grid: GridLayout
    private let sections: [Range<Int>]
    /// A photo and where in the window it is to be once this layout is in use.
    private let anchor: (photo: Int, y: CGFloat)?

    init(grid: GridLayout, months: [Range<Int>], anchor: (photo: Int, y: CGFloat)? = nil) {
        self.grid = grid
        sections = months
        self.anchor = anchor
        super.init()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("made in code only") }

    func photo(at path: IndexPath) -> Int { sections[path.section].lowerBound + path.item }

    func path(of photo: Int) -> IndexPath {
        let section = sections.firstIndex(from: 0) { $0.upperBound > photo }
        return IndexPath(item: photo - sections[section].lowerBound, section: section)
    }

    override var collectionViewContentSize: CGSize { CGSize(width: grid.metrics.width, height: grid.height) }

    override func layoutAttributesForElements(in rect: CGRect) -> [UICollectionViewLayoutAttributes]? {
        // Without room for them there are none: they would draw over what is beside them.
        let headings = grid.metrics.headingHeight > 0 ? grid.months(from: rect.minY, to: rect.maxY).map { heading(of: $0) } : []
        return headings + grid.photos(from: rect.minY, to: rect.maxY).map { attributes(of: $0, at: path(of: $0)) }
    }

    override func layoutAttributesForItem(at path: IndexPath) -> UICollectionViewLayoutAttributes? {
        // While layouts change it is asked for what only the old one had.
        guard sections.indices.contains(path.section), path.item < sections[path.section].count else { return nil }
        return attributes(of: photo(at: path), at: path)
    }

    override func layoutAttributesForSupplementaryView(ofKind kind: String, at path: IndexPath) -> UICollectionViewLayoutAttributes? {
        grid.months.indices.contains(path.section) ? heading(of: path.section) : nil
    }

    override func shouldInvalidateLayout(forBoundsChange bounds: CGRect) -> Bool { false }

    override func targetContentOffset(forProposedContentOffset proposed: CGPoint) -> CGPoint {
        guard let collectionView, let anchor else { return proposed }
        let insets = collectionView.adjustedContentInset
        let last = max(-insets.top, grid.height + insets.bottom - collectionView.bounds.height)
        var wanted = grid.frames[anchor.photo].midY - anchor.y
        // All of the header or nothing of it.
        if let first = grid.months.first, wanted + insets.top < first.top { wanted = -insets.top }
        return CGPoint(x: proposed.x, y: min(max(wanted, -insets.top), last))
    }

    private func attributes(of photo: Int, at path: IndexPath) -> UICollectionViewLayoutAttributes {
        let attributes = UICollectionViewLayoutAttributes(forCellWith: path)
        attributes.frame = grid.frames[photo]
        return attributes
    }

    private func heading(of month: Int) -> UICollectionViewLayoutAttributes {
        let kind = UICollectionView.elementKindSectionHeader
        let attributes = UICollectionViewLayoutAttributes(forSupplementaryViewOfKind: kind, with: IndexPath(item: 0, section: month))
        let place = grid.months[month]
        attributes.frame = CGRect(x: 0, y: place.top, width: grid.metrics.width, height: place.photosTop - place.top)
        return attributes
    }
}

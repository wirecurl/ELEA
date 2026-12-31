import CoreGraphics

/// The zoom levels of the grid, by how many photos there are across. Android and the web app have the same, and beyond
/// them denser ones without months.
nonisolated enum GridLevel {
    static let columns = [2, 3, 5, 8, 12, 18]

    /// A level is offered only while its photos are at least this wide.
    private static let leastCell: CGFloat = 16
    /// Below this width the grid is laid out for a phone.
    static let narrow: CGFloat = 640

    static func count(width: CGFloat) -> Int {
        max(1, columns.prefix { GridMetrics(width: width, columns: $0).cell >= leastCell }.count)
    }

    /// The level to begin with: photos of about 110 points on a phone and 190 on larger screens.
    static func standard(width: CGFloat) -> Int {
        let target: CGFloat = width < narrow ? 110 : 190
        let distance = { (level: Int) in abs(GridMetrics(width: width, columns: columns[level]).cell - target) }
        return (0..<count(width: width)).min { distance($0) < distance($1) } ?? 0
    }
}

/// The sizes of the grid at one width and zoom level, in points.
nonisolated struct GridMetrics: Equatable {
    let width: CGFloat
    let columns: Int
    /// The side of a square photo, and the height that rows of photos in their own shapes aim for.
    let cell: CGFloat
    let gap: CGFloat
    /// Whether photos keep their own shapes, in rows that fill the width.
    let isJustified: Bool
    /// Of the line with the month, above its photos.
    let headingHeight: CGFloat
    /// Between the last photos of a month and the next heading.
    let monthGap: CGFloat

    /// `textScale` is how much larger than usual text is. Without `hasMonths` nothing parts the photos.
    init(width: CGFloat, columns: Int, textScale: CGFloat = 1, hasMonths: Bool = true) {
        func cell(gap: CGFloat) -> CGFloat { max(1, (width - gap * CGFloat(columns - 1)) / CGFloat(columns)) }
        let isRoomy = columns <= 8 || cell(gap: 3) >= 150
        let isNarrow = width < GridLevel.narrow
        self.width = width
        self.columns = columns
        gap = isRoomy ? 3 : 1
        self.cell = cell(gap: gap)
        isJustified = isRoomy
        headingHeight = hasMonths ? (isNarrow ? 52 : 68) * max(1, textScale) : 0
        monthGap = isNarrow ? 16 : 24
    }
}

/// Where every photo is at one width and zoom level, from their shapes alone, so nothing moves when pictures arrive.
nonisolated struct GridLayout: Equatable {
    struct Month: Equatable {
        /// Of its heading.
        let top: CGFloat
        /// Of its first photos.
        let photosTop: CGFloat
        let bottom: CGFloat
    }

    let metrics: GridMetrics
    private(set) var frames: [CGRect] = []
    private(set) var months: [Month] = []
    private(set) var height: CGFloat
    private var tallest: CGFloat

    /// Lays out months of these photos, whose shapes `ratio` tells as width over height, from `top` on.
    init(months: [Range<Int>], ratio: (Int) -> CGFloat, metrics: GridMetrics, top: CGFloat = 0) {
        self.metrics = metrics
        tallest = metrics.cell
        height = top
        frames.reserveCapacity(months.last?.upperBound ?? 0)
        for photos in months {
            let monthTop = self.months.isEmpty ? top : height + metrics.monthGap
            let photosTop = monthTop + metrics.headingHeight
            height = metrics.isJustified ? justify(photos, ratio, from: photosTop) : tile(photos.count, from: photosTop)
            self.months.append(Month(top: monthTop, photosTop: photosTop, bottom: height))
        }
    }

    /// The photos that reach into `top` to `bottom`, with a few around them.
    func photos(from top: CGFloat, to bottom: CGFloat) -> Range<Int> {
        // They start in reading order, so their tops only grow.
        let first = frames.firstIndex(from: 0) { $0.minY >= top - tallest }
        return first..<frames.firstIndex(from: first) { $0.minY >= bottom }
    }

    /// The months whose heading or photos reach into `top` to `bottom`.
    func months(from top: CGFloat, to bottom: CGFloat) -> Range<Int> {
        let first = months.firstIndex(from: 0) { $0.bottom >= top }
        return first..<months.firstIndex(from: first) { $0.top >= bottom }
    }

    /// The month at `y`, or the nearest above; the first one above all.
    func month(at y: CGFloat) -> Int { max(0, months.firstIndex(from: 0) { $0.top > y } - 1) }

    /// The photo at a point or the one nearest to it; nil only without any.
    func photo(near point: CGPoint) -> Int? {
        guard !frames.isEmpty else { return nil }
        let across = photos(from: point.y, to: point.y + 1).filter { frames[$0].minY <= point.y && point.y <= frames[$0].maxY }
        let distance = { (index: Int) in max(frames[index].minX - point.x, point.x - frames[index].maxX, 0) }
        // Beside a heading or in a gap: the nearest one below, or else the last above.
        return across.min { distance($0) < distance($1) }
            ?? min(frames.firstIndex(from: 0) { $0.minY >= point.y }, frames.count - 1)
    }

    private mutating func tile(_ count: Int, from top: CGFloat) -> CGFloat {
        let pitch = metrics.cell + metrics.gap
        for index in 0..<count {
            let (row, column) = index.quotientAndRemainder(dividingBy: metrics.columns)
            let origin = CGPoint(x: CGFloat(column) * pitch, y: top + CGFloat(row) * pitch)
            frames.append(CGRect(origin: origin, size: CGSize(width: metrics.cell, height: metrics.cell)))
        }
        let rows = (count + metrics.columns - 1) / metrics.columns
        return top + max(0, CGFloat(rows) * pitch - metrics.gap)
    }

    /// Breaks photos into rows that fill the width at about the height of a cell. A row breaks before or after the photo
    /// that makes it overflow, whichever leaves its height nearer to that. The last one is not stretched.
    private mutating func justify(_ photos: Range<Int>, _ ratio: (Int) -> CGFloat, from top: CGFloat) -> CGFloat {
        let target = metrics.cell
        var y = top
        var row: [CGFloat] = []
        var sum: CGFloat = 0

        func filling(_ count: Int, _ ratios: CGFloat) -> CGFloat {
            (metrics.width - CGFloat(count - 1) * metrics.gap) / ratios
        }
        func finish(_ height: CGFloat) {
            var x: CGFloat = 0
            for ratio in row {
                frames.append(CGRect(x: x, y: y, width: ratio * height, height: height))
                x += ratio * height + metrics.gap
            }
            tallest = max(tallest, height)
            y += height + metrics.gap
            row.removeAll(keepingCapacity: true)
            sum = 0
        }

        for index in photos {
            // Shown at most this much wider or taller than square; the rest is cut off.
            let shape = min(max(ratio(index), 0.5), 2.5)
            let overflows = (sum + shape) * target + CGFloat(row.count) * metrics.gap >= metrics.width
            if overflows, !row.isEmpty {
                let with = filling(row.count + 1, sum + shape)
                let without = filling(row.count, sum)
                // Nearer as a ratio: without / target < target / with.
                if without * with < target * target { finish(without) }
            }
            row.append(shape)
            sum += shape
            if sum * target + CGFloat(row.count - 1) * metrics.gap >= metrics.width { finish(filling(row.count, sum)) }
        }
        if !row.isEmpty { finish(target) }
        return photos.isEmpty ? top : y - metrics.gap
    }
}

import CoreGraphics
import Testing

@testable import Elea

struct GridLayoutTests {
    private let phone: CGFloat = 402

    private func layout(_ counts: [Int], ratio: @escaping (Int) -> CGFloat = { _ in 1.5 }, columns: Int, top: CGFloat = 0) -> GridLayout {
        var months: [Range<Int>] = []
        for count in counts {
            let first = months.last?.upperBound ?? 0
            months.append(first..<first + count)
        }
        return GridLayout(months: months, ratio: ratio, metrics: GridMetrics(width: phone, columns: columns), top: top)
    }

    @Test func `begins with three across on a phone`() {
        #expect(GridLevel.columns[GridLevel.standard(width: phone)] == 3)
        #expect(GridLevel.count(width: phone) == 6)
        #expect(GridLevel.columns[GridLevel.standard(width: 1024)] == 5)
        #expect(GridLevel.count(width: 100) == 3)
        #expect(GridLevel.count(width: 1) == 1)
    }

    @Test(arguments: [2, 3, 5, 8])
    func `rows fill the width with the shapes of the photos`(columns: Int) {
        let ratios: [CGFloat] = [1.5, 0.75, 1.33, 0.56, 2.2, 1, 4, 0.2]
        let grid = layout([97], ratio: { ratios[$0 % ratios.count] }, columns: columns)
        let rows = Dictionary(grouping: grid.frames, by: \.minY).sorted { $0.key < $1.key }.map(\.value)
        #expect(rows.count > 1)
        for row in rows.dropLast() {
            #expect(abs(row[row.count - 1].maxX - phone) < 0.01)
            #expect(row.allSatisfy { $0.height == row[0].height })
            for (left, right) in zip(row, row.dropFirst()) { #expect(abs(right.minX - left.maxX - 3) < 0.01) }
        }
        for (upper, lower) in zip(rows, rows.dropFirst()) { #expect(abs(lower[0].minY - upper[0].maxY - 3) < 0.01) }
        #expect(grid.frames[6].width / grid.frames[6].height == 2.5, "a panorama is cut off")
        #expect(grid.frames.count == 97)
    }

    @Test func `the last row of a month keeps its height`() {
        let grid = layout([1, 2], columns: 3)
        #expect(grid.frames[0].height == grid.metrics.cell)
        #expect(grid.months[1].top == grid.months[0].bottom + grid.metrics.monthGap)
        #expect(grid.months[1].photosTop - grid.months[1].top == grid.metrics.headingHeight)
        #expect(grid.height == grid.frames[2].maxY)
    }

    @Test func `dense levels are squares`() {
        let grid = layout([13, 1], columns: 12, top: 100)
        #expect(grid.months[0].top == 100)
        #expect(grid.frames.allSatisfy { $0.width == grid.metrics.cell && $0.height == grid.metrics.cell })
        #expect(abs(grid.frames[11].maxX - phone) < 0.01)
        #expect(grid.frames[12].minX == 0 && grid.frames[12].minY > grid.frames[11].maxY)
    }

    @Test(arguments: [3, 18])
    func `finds what is on the screen`(columns: Int) {
        let grid = layout([40, 0, 300, 5], ratio: { $0 % 3 == 0 ? 0.6 : 1.7 }, columns: columns)
        for top in stride(from: CGFloat(0), to: grid.height, by: 137) {
            let found = grid.photos(from: top, to: top + 500)
            for (index, frame) in grid.frames.enumerated() where frame.maxY > top && frame.minY < top + 500 {
                #expect(found.contains(index))
            }
            let months = grid.months(from: top, to: top + 500)
            for (index, month) in grid.months.enumerated() where month.bottom > top && month.top < top + 500 {
                #expect(months.contains(index))
            }
        }
        #expect(grid.photos(from: grid.height + 5000, to: grid.height + 6000).isEmpty)
        #expect(grid.month(at: -50) == 0)
        #expect(grid.month(at: grid.height) == 3)
    }

    @Test func `finds the photo nearest to a point`() {
        let grid = layout([5, 5], columns: 3)
        for (index, frame) in grid.frames.enumerated() {
            #expect(grid.photo(near: CGPoint(x: frame.midX, y: frame.midY)) == index)
        }
        #expect(grid.photo(near: CGPoint(x: 200, y: grid.months[1].top + 5)) == 5, "below a heading")
        #expect(grid.photo(near: CGPoint(x: 0, y: grid.height + 100)) == 9)
        #expect(layout([], columns: 3).photo(near: .zero) == nil)
    }

    @Test func `tells scrolling far from looking`() {
        var pace = Pace()
        for step in 0..<10 { pace.move(to: CGFloat(step) * 20, height: 800, at: Double(step) / 60) }
        #expect(!pace.isFar)
        for step in 10..<30 { pace.move(to: CGFloat(step) * 200, height: 800, at: Double(step) / 60) }
        #expect(pace.isFar)
    }
}

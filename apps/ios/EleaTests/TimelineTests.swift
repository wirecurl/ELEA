import EleaEngine
import Foundation
import SwiftUI
import Testing
import UIKit

@testable import Elea

struct TimelineTests {
    private func clock(_ year: Int, _ month: Int, _ day: Int, _ hour: Int = 0) throws -> Int64 {
        let date = Calendar.clock.date(from: DateComponents(year: year, month: month, day: day, hour: hour))
        return Int64(try #require(date).timeIntervalSince1970)
    }

    @Test func `parts the photos by the month on the clock where they were taken`() throws {
        let taken = try [clock(2026, 2, 1), clock(2026, 1, 31, 23), clock(2026, 1, 1), clock(2025, 1, 15), clock(1969, 7, 20)]
        let timeline = Timeline(taken.enumerated().map { .sample(Int64($0), taken: $1) })
        #expect(timeline.months.map(\.photos) == [0..<1, 1..<3, 3..<4, 4..<5])
        #expect(
            try timeline.months.map { Int64($0.start.timeIntervalSince1970) } == [
                clock(2026, 2, 1), clock(2026, 1, 1), clock(2025, 1, 1), clock(1969, 7, 1),
            ]
        )
        #expect((0..<5).map(timeline.month) == [0, 1, 1, 2, 3])
        #expect(Timeline().months.isEmpty)
    }

    @MainActor
    @Test func `shows the time on the clock there wherever the device is`() throws {
        let photo = try Photo.sample(1, taken: clock(2026, 1, 31, 23))
        for text in [photo.day, photo.time] {
            let pictures = try [0, 9].map {
                let zone = try #require(TimeZone(secondsFromGMT: $0 * 3600))
                let picture = ImageRenderer(content: text.environment(\.timeZone, zone)).uiImage
                return try #require(picture?.pngData())
            }
            #expect(pictures[0] == pictures[1])
        }
    }

    @Test func `goes on without months in another order`() throws {
        let photos: [Photo] = try [.sample(1, taken: clock(2025, 1, 1)), .sample(2, taken: clock(2026, 5, 1)), .sample(3, taken: 0)]
        let timeline = Timeline(photos, hasMonths: false)
        #expect(timeline.months.map(\.photos) == [0..<3])
        #expect(timeline != Timeline(photos) && !timeline.hasPlaces(of: Timeline(photos)))
        #expect(Timeline(hasMonths: false).months.isEmpty)
    }

    @Test func `parts the photos of an album that begins with the oldest`() throws {
        let taken = try [clock(2025, 1, 15), clock(2026, 1, 1), clock(2026, 1, 31), clock(2026, 2, 1)]
        let timeline = Timeline(taken.enumerated().map { .sample(Int64($0), taken: $1) })
        #expect(timeline.months.map(\.photos) == [0..<1, 1..<3, 3..<4])
    }

    @Test func `finds a photo by its key`() {
        let timeline = Timeline([.sample(7), .sample(3)])
        #expect(timeline.index(of: 3) == 1)
        #expect(timeline.index(of: 4) == nil)
    }

    @Test func `tells what moves photos from what only changes them`() {
        let timeline = Timeline([.sample(1), .sample(2)])
        #expect(Timeline([.sample(1, isFavorite: true), .sample(2, version: 5)]).hasPlaces(of: timeline))
        #expect(!Timeline([.sample(1)]).hasPlaces(of: timeline))
        #expect(!Timeline([.sample(2), .sample(1)]).hasPlaces(of: timeline))
        #expect(!Timeline([.sample(1, ratio: 1), .sample(2)]).hasPlaces(of: timeline))
    }

    @Test func `is there in time for a large library`() throws {
        let photos = (0..<100_000).map { Photo.sample($0, taken: 1_798_137_000 - $0 * 5000) }
        let time = ContinuousClock().measure { _ = Timeline(photos) }
        // Far more than it takes, as tests are built without optimisation.
        #expect(time < .seconds(2))
    }
}

private struct NoPictures: PictureSource {
    func kept(_ key: Int64, _ size: PictureSize) async -> LoadedPicture? { nil }
    func fetched(_ key: Int64, _ size: PictureSize) async -> LoadedPicture? { nil }
}

@MainActor
struct PhotoGridTests {
    @Test func `goes on when months go and when they stop to matter`() throws {
        let grid = PhotoGridController(loader: PictureLoader(source: NoPictures()))
        grid.view.frame = CGRect(x: 0, y: 0, width: 402, height: 874)
        let photos: [Photo] = [.sample(1), .sample(2), .sample(3, taken: 0), .sample(4, taken: 0)]
        let collection = try #require(grid.view.subviews.compactMap { $0 as? UICollectionView }.first)
        for timeline in [Timeline(photos), Timeline([photos[0]]), Timeline(photos), Timeline(photos, hasMonths: false), Timeline()] {
            grid.show(timeline, header: AnyView(EmptyView()))
            grid.view.layoutIfNeeded()
            #expect(collection.indexPathsForVisibleItems.count == timeline.photos.count)
            let headings = collection.indexPathsForVisibleSupplementaryElements(ofKind: UICollectionView.elementKindSectionHeader)
            #expect(headings.count == (timeline.hasMonths ? timeline.months.count : 0))
        }
    }

    @Test func `keeps photos picked when others come and go`() throws {
        let grid = PhotoGridController(loader: PictureLoader(source: NoPictures()))
        grid.view.frame = CGRect(x: 0, y: 0, width: 402, height: 874)
        let collection = try #require(grid.view.subviews.compactMap { $0 as? UICollectionView }.first)
        func picked() -> [Int64] { (collection.indexPathsForSelectedItems ?? []).map(\.item).sorted().map { grid.timeline.photos[$0].key } }
        grid.show(Timeline([.sample(1), .sample(2), .sample(3)]), header: AnyView(EmptyView()))
        grid.view.layoutIfNeeded()
        grid.select([1, 3], isSelecting: true)
        #expect(picked() == [1, 3] && collection.isEditing)
        grid.show(Timeline([.sample(4), .sample(1), .sample(3)]), header: AnyView(EmptyView()))
        #expect(picked() == [1, 3])
        grid.select([1, 4], isSelecting: true)
        #expect(picked() == [4, 1])

        var told: [Set<Int64>] = []
        grid.onChoose = { told.append($0) }
        grid.collectionView(collection, didSelectItemAt: IndexPath(item: 2, section: 0))
        grid.collectionView(collection, didDeselectItemAt: IndexPath(item: 0, section: 0))
        #expect(told == [[1, 3, 4], [1, 3]])
        grid.select([], isSelecting: false)
        #expect(picked().isEmpty && !collection.isEditing)
        var opened: Int64?
        grid.onOpen = { opened = $0 }
        grid.collectionView(collection, didSelectItemAt: IndexPath(item: 1, section: 0))
        #expect(opened == 1)
    }

    @Test func `picks the photos under a finger and goes on past the edge`() throws {
        let grid = PhotoGridController(loader: PictureLoader(source: NoPictures()))
        grid.view.frame = CGRect(x: 0, y: 0, width: 402, height: 874)
        grid.show(Timeline((1...200).map { Photo.sample($0) }), header: AnyView(EmptyView()))
        grid.view.layoutIfNeeded()
        let collection = try #require(grid.view.subviews.compactMap { $0 as? UICollectionView }.first)
        let order = grid.timeline.photos.map(\.key)
        func middle(_ item: Int) throws -> CGPoint {
            let place = try #require(collection.layoutAttributesForItem(at: IndexPath(item: item, section: 0)))
            return grid.view.convert(place.center, from: collection)
        }
        var told: Set<Int64> = []
        grid.onChoose = { told = $0 }
        #expect(!grid.sweeper.isEnabled)
        grid.select([], isSelecting: true)
        #expect(grid.sweeper.isEnabled)

        grid.sweeper.begin(at: try middle(1))
        #expect(told == [order[1]])
        grid.sweeper.move(to: try middle(6))
        #expect(told == Set(order[1...6]) && collection.indexPathsForSelectedItems?.count == 6)
        grid.sweeper.move(to: try middle(3))
        #expect(told == Set(order[1...3]))
        grid.sweeper.move(to: CGPoint(x: 401, y: try middle(3).y))
        #expect(told.contains(order[1]) && told.count >= 3, "between photos and beside them it is the nearest")
        grid.sweeper.crawl(for: 1)
        #expect(collection.contentOffset.y <= 0, "away from the edge nothing moves")
        grid.sweeper.move(to: CGPoint(x: 200, y: 860))
        let before = told.count
        grid.sweeper.crawl(for: 0.5)
        #expect(collection.contentOffset.y > 0 && told.count > before)
        for _ in 0..<100 { grid.sweeper.crawl(for: 1) }
        #expect(collection.contentOffset.y == collection.contentSize.height + collection.contentInset.bottom - 874, "not past the end")
        grid.sweeper.end()

        grid.sweeper.move(to: try middle(150))
        #expect(told.count > before, "without a finger down nothing happens")
        grid.select([order[199]], isSelecting: true)
        grid.sweeper.begin(at: try middle(199))
        #expect(told.isEmpty, "begun on a picked one it lets go")
        grid.select([], isSelecting: false)
        #expect(!grid.sweeper.isEnabled)
        grid.sweeper.begin(at: CGPoint(x: 1, y: 5000))
        #expect(told.isEmpty, "beside the photos nothing begins")
    }
}

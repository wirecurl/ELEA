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
}

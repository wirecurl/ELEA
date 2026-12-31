import EleaEngine
import Synchronization
import Testing
import UIKit

@testable import Elea

/// Answers from two shelves and notes what it was asked.
private nonisolated final class Shelves: PictureSource {
    struct Books {
        var kept: [Int64: LoadedPicture] = [:]
        var server: [Int64: LoadedPicture] = [:]
        var fetches: [Int64] = []
    }

    let books = Mutex(Books())

    func kept(_ key: Int64, _ size: PictureSize) async -> LoadedPicture? { books.withLock { $0.kept[key] } }

    func fetched(_ key: Int64, _ size: PictureSize) async -> LoadedPicture? {
        books.withLock {
            $0.fetches.append(key)
            return $0.server[key]
        }
    }
}

@MainActor
struct PictureLoaderTests {
    private let shelves = Shelves()

    private func picture(version: UInt32 = 1) throws -> LoadedPicture {
        let pixels = Data(repeating: 200, count: 16 * 16 * 4)
        return try #require(LoadedPicture(Picture(width: 16, height: 16, pixels: pixels, version: version, standsIn: false)))
    }

    private func wait(until isTrue: () -> Bool) async throws {
        for _ in 0..<300 where !isTrue() { try await Task.sleep(for: .milliseconds(10)) }
        #expect(isTrue())
    }

    @Test func `takes what the device has and asks the server for the rest`() async throws {
        let (kept, fetched) = try (picture(), picture())
        shelves.books.withLock {
            $0.kept[1] = kept
            $0.server[2] = fetched
        }
        let loader = PictureLoader(source: shelves)
        var arrived: [Int64] = []
        loader.onArrival = { arrived.append($0) }
        loader.want([.sample(1), .sample(2)], size: .tile, fetches: false)
        try await wait { arrived == [1] }
        #expect(shelves.books.withLock { $0.fetches }.isEmpty)
        loader.want([.sample(1), .sample(2)], size: .tile, fetches: true)
        try await wait { arrived == [1, 2] }
        #expect(loader[1] === kept.image && loader[2] === fetched.image)
        #expect(shelves.books.withLock { $0.fetches } == [2])
    }

    @Test func `shows the picture of before until the new one is there`() async throws {
        let (old, new) = try (picture(version: 1), picture(version: 2))
        shelves.books.withLock { $0.kept[1] = old }
        let loader = PictureLoader(source: shelves)
        loader.want([.sample(1, version: 2)], size: .tile, fetches: true)
        try await wait { shelves.books.withLock { $0.fetches } == [1] }
        #expect(loader[1] === old.image)
        shelves.books.withLock { $0.server[1] = new }
        loader.want([.sample(1, version: 2)], size: .tile, fetches: true)
        try await Task.sleep(for: .milliseconds(50))
        #expect(shelves.books.withLock { $0.fetches } == [1], "what failed is not asked for again and again")
        loader.retry()
        try await wait { loader[1] === new.image }
    }

    @Test func `drops the pictures that went out of sight first`() async throws {
        let all = (1...8).map { Int64($0) }
        let one = try picture()
        shelves.books.withLock { books in for key in all { books.kept[key] = one } }
        let loader = PictureLoader(source: shelves, limit: 16 * 16 * 4 * 4)
        for key in all {
            loader.want([.sample(key)], size: .tile, fetches: false)
            try await wait { loader[key] != nil }
        }
        #expect(loader[1] == nil)
        #expect(loader[8] != nil)
        // All of these are on the screen, however little room there is.
        loader.want(all.map { .sample($0) }, size: .tile, fetches: false)
        try await wait { all.allSatisfy { loader[$0] != nil } }
    }

    @Test func `turns pixels into a picture`() throws {
        let red = Picture(width: 2, height: 1, pixels: Data([255, 0, 0, 255, 0, 0, 255, 255]), version: 3, standsIn: true)
        let loaded = try #require(LoadedPicture(red))
        #expect(loaded.image.size == CGSize(width: 2, height: 1))
        #expect(loaded.version == 3 && loaded.standsIn)
        #expect(LoadedPicture(Picture(width: 0, height: 0, pixels: Data(), version: 0, standsIn: false)) == nil)
    }
}

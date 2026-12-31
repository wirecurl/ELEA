import EleaEngine
import Foundation

/// The files on their way to the server. The system sends from files only, also after the app has ended, so each is
/// copied out of the photo library first and removed once the server has it.
nonisolated struct Staging: Sendable {
    /// Enough for the system to go on for a while after the person leaves the app, and little beside a photo library.
    static let mostFiles = 60
    static let mostBytes: UInt64 = 512 << 20
    /// What stays free on the phone.
    static let leastFree: Int64 = 1 << 30

    let folder: URL

    static var standard: Staging {
        Staging(folder: .applicationSupportDirectory.appending(path: "Library/Sending", directoryHint: .isDirectory))
    }

    func open() throws { try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true) }

    /// Where a file is read to before it is known what becomes of it.
    func draft() -> URL { folder.appending(path: UUID().uuidString + ".draft") }

    func file(_ id: String) -> URL { folder.appending(path: name(id)) }

    /// The file whose bytes are the body of the request: the whole one, or a copy of the part it asks for.
    func body(_ upload: Upload) throws -> URL {
        let whole = file(upload.id)
        let size = try whole.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? 0
        if upload.offset == 0, upload.length == size { return whole }
        let part = folder.appending(path: name(upload.id) + ".part")
        try Data().write(to: part)
        let (source, target) = (try FileHandle(forReadingFrom: whole), try FileHandle(forWritingTo: part))
        defer {
            try? source.close()
            try? target.close()
        }
        try source.seek(toOffset: upload.offset)
        var left = Int(upload.length)
        while left > 0 {
            guard let bytes = try source.read(upToCount: min(left, 4 << 20)), !bytes.isEmpty else {
                throw CocoaError(.fileReadCorruptFile)
            }
            try target.write(contentsOf: bytes)
            left -= bytes.count
        }
        return part
    }

    func remove(_ id: String) {
        for url in [file(id), folder.appending(path: name(id) + ".part")] { try? FileManager.default.removeItem(at: url) }
    }

    /// Removes what belongs to none of these uploads, as an app that was ended in the middle leaves behind.
    func keep(_ ids: some Sequence<String>) {
        let kept = Set(ids.map(name))
        for url in files where !kept.contains(url.deletingPathExtension().lastPathComponent) {
            try? FileManager.default.removeItem(at: url)
        }
    }

    var isFull: Bool {
        let sizes = files.map { UInt64((try? $0.resourceValues(forKeys: [.fileSizeKey]))?.fileSize ?? 0) }
        return sizes.count >= Self.mostFiles || sizes.reduce(0, +) >= Self.mostBytes
    }

    var hasRoom: Bool {
        // A URL remembers what it was asked before.
        var folder = folder
        folder.removeAllCachedResourceValues()
        // Finding out what the system could clear away takes long, so only when there is not enough without.
        let free = try? folder.resourceValues(forKeys: [.volumeAvailableCapacityKey]).volumeAvailableCapacity
        if let free, free >= Self.leastFree { return true }
        let values = try? folder.resourceValues(forKeys: [.volumeAvailableCapacityForImportantUsageKey])
        return (values?.volumeAvailableCapacityForImportantUsage).map { $0 >= Self.leastFree } ?? true
    }

    private var files: [URL] {
        (try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: [.fileSizeKey])) ?? []
    }

    /// An id has a slash in it.
    private func name(_ id: String) -> String { id.replacing("/", with: "-") }
}

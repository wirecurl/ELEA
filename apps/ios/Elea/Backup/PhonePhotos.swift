import EleaEngine
import Foundation

/// What the person lets the app see of the photo library of the phone.
nonisolated enum PhotoAccess: Sendable {
    /// Nobody was asked yet.
    case unasked
    case denied
    /// Only photos the person picked; new ones are not among them.
    case some
    case all

    var isAny: Bool { self == .some || self == .all }
}

/// What is in the photo library, up to where it was `seen`.
nonisolated enum PhotoChanges: Sendable {
    case all([PhoneAsset], seen: Data)
    case since([PhoneAsset], gone: [String], seen: Data)
}

nonisolated enum ReadFailure: Error {
    /// The original has to come from iCloud first.
    case inCloud
    case failed
    case cancelled
}

/// An asset with its files as they were when it was looked up, which takes the library far longer than all else but
/// reading them.
nonisolated protocol PhonePhoto: Sendable {
    var files: [PhoneFile] { get }
    /// Reads a file once, which writes it to `target` and hashes it.
    func read(_ role: FileRole, to target: URL, fromCloud: Bool) async throws(ReadFailure) -> ReadFile
}

/// The photo library of the phone.
nonisolated protocol PhonePhotos: Sendable {
    var access: PhotoAccess { get }
    func ask() async -> PhotoAccess
    /// Tells whenever something in the library changed, from the first time somebody asks for it.
    func arrivals() -> AsyncStream<Void>
    /// What changed since the library was `seen`, or all there is when nobody knows.
    func changes(since seen: Data?) throws -> PhotoChanges
    /// Those of the assets that are still there, by their id.
    func find(_ localIds: [String]) -> [String: any PhonePhoto]
}

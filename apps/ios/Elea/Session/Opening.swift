import EleaEngine
import Foundation

/// The engine on the folders of the app.
nonisolated func openEngine(listener: any Listener) throws -> any EngineProtocol {
    var data = URL.applicationSupportDirectory.appending(path: "Library", directoryHint: .isDirectory)
    try FileManager.default.createDirectory(at: data, withIntermediateDirectories: true)
    // The server has all of it, and the token that belongs to it never leaves this device.
    var values = URLResourceValues()
    values.isExcludedFromBackup = true
    try data.setResourceValues(values)
    let cache = URL.cachesDirectory.appending(path: "Library", directoryHint: .isDirectory)
    return try Engine.open(
        data: data.path(percentEncoded: false),
        cache: cache.path(percentEncoded: false),
        vault: KeychainVault(),
        listener: listener
    )
}

/// Runs what blocks its thread on one that may be: those of Swift's tasks are few.
nonisolated func blocking<Value: Sendable>(_ work: @escaping @Sendable () throws -> Value) async throws(Problem) -> Value {
    let result = await withCheckedContinuation { continuation in
        DispatchQueue.global(qos: .userInitiated).async { continuation.resume(returning: Result(catching: work)) }
    }
    switch result {
    case .success(let value): return value
    case .failure(let problem as Problem): throw problem
    case .failure(let error): throw .Failed(details: error.localizedDescription)
    }
}

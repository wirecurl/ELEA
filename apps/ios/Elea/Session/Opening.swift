import EleaEngine
import Foundation
import VideoToolbox

/// The engine on the folders of the app.
nonisolated func openEngine(listener: any Listener) throws -> any EngineProtocol {
    var data = URL.applicationSupportDirectory.appending(path: "Library", directoryHint: .isDirectory)
    try FileManager.default.createDirectory(at: data, withIntermediateDirectories: true)
    // The server has all of it, and the token that belongs to it never leaves this device.
    var values = URLResourceValues()
    values.isExcludedFromBackup = true
    try data.setResourceValues(values)
    let cache = URL.cachesDirectory.appending(path: "Library", directoryHint: .isDirectory)
    let engine = try Engine.open(
        data: data.path(percentEncoded: false),
        cache: cache.path(percentEncoded: false),
        vault: KeychainVault(),
        listener: listener
    )
    // Of all iPhones that run the app; those with a decoder for it play AV1 as well.
    let codecs = ["h264", "hevc", "aac", "mp3"] + (VTIsHardwareDecodeSupported(kCMVideoCodecType_AV1) ? ["av1"] : [])
    engine.setVideoCodecs(codecs: codecs.joined(separator: ","))
    return engine
}

/// Runs what blocks its thread on one that may be: those of Swift's tasks are few. What nobody waits for, a task of low
/// priority, leaves the fast cores alone.
nonisolated func blocking<Value: Sendable>(_ work: @escaping @Sendable () throws -> Value) async throws(Problem) -> Value {
    let priority: DispatchQoS.QoSClass = Task.currentPriority <= .utility ? .utility : .userInitiated
    let result = await withCheckedContinuation { continuation in
        DispatchQueue.global(qos: priority).async { continuation.resume(returning: Result(catching: work)) }
    }
    switch result {
    case .success(let value): return value
    case .failure(let problem as Problem): throw problem
    case .failure(let error): throw .Failed(details: error.localizedDescription)
    }
}

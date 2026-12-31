import Foundation

/// The address of a server as a person knows it: `photos.example.com`, and with all else that tells it from others.
nonisolated func serverName(_ address: String) -> String {
    var name = address[...]
    if name.hasPrefix("https://") { name = name.dropFirst("https://".count) }
    if name.hasSuffix("/") { name = name.dropLast() }
    return String(name)
}

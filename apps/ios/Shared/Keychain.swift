import Foundation
import Security

/// Secrets for this device only, so neither a backup nor another device gets them, and from the first unlock on, for
/// what happens with the screen off. What the app stores the extension reads: it is in the app's group.
nonisolated struct Keychain: Sendable {
    struct Failure: LocalizedError {
        let status: OSStatus
        var errorDescription: String? { SecCopyErrorMessageString(status, nil) as String? ?? "OSStatus \(status)" }
    }

    let service: String

    func load(_ account: String) throws(Failure) -> Data? {
        var query = item(account)
        query[kSecReturnData] = true
        var found: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &found)
        if status == errSecItemNotFound { return nil }
        guard status == errSecSuccess, let data = found as? Data else { throw Failure(status: status) }
        return data
    }

    func save(_ account: String, _ secret: Data) throws(Failure) {
        let values: [CFString: Any] = [
            kSecValueData: secret,
            kSecAttrAccessible: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
        ]
        // Replaced and not deleted first: were the app to end in between, the account would be signed out.
        var status = SecItemUpdate(item(account) as CFDictionary, values as CFDictionary)
        if status == errSecItemNotFound { status = SecItemAdd(item(account).merging(values) { $1 } as CFDictionary, nil) }
        if status != errSecSuccess { throw Failure(status: status) }
    }

    func delete(_ account: String) throws(Failure) {
        let status = SecItemDelete(item(account) as CFDictionary)
        if status != errSecSuccess, status != errSecItemNotFound { throw Failure(status: status) }
    }

    private func item(_ account: String) -> [CFString: Any] {
        [kSecClass: kSecClassGenericPassword, kSecAttrService: service, kSecAttrAccount: account, kSecUseDataProtectionKeychain: true]
    }
}

import EleaEngine
import Foundation
import Security

/// The tokens of accounts, for this device only, so neither a backup nor another device gets them, and from the first
/// unlock on, for what the app does with the screen off.
nonisolated final class KeychainVault: Vault {
    let service: String

    init(service: String = "elea.session") { self.service = service }

    func load(account: String) throws(VaultError) -> String? {
        var query = item(account)
        query[kSecReturnData] = true
        var found: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &found)
        if status == errSecItemNotFound { return nil }
        guard status == errSecSuccess, let data = found as? Data else { throw failure(status) }
        return String(data: data, encoding: .utf8)
    }

    func save(account: String, secret: String) throws(VaultError) {
        let values: [CFString: Any] = [
            kSecValueData: Data(secret.utf8),
            kSecAttrAccessible: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
        ]
        // Replaced and not deleted first: were the app to end in between, the account would be signed out.
        var status = SecItemUpdate(item(account) as CFDictionary, values as CFDictionary)
        if status == errSecItemNotFound { status = SecItemAdd(item(account).merging(values) { $1 } as CFDictionary, nil) }
        if status != errSecSuccess { throw failure(status) }
    }

    func delete(account: String) throws(VaultError) {
        let status = SecItemDelete(item(account) as CFDictionary)
        if status != errSecSuccess, status != errSecItemNotFound { throw failure(status) }
    }

    private func item(_ account: String) -> [CFString: Any] {
        [kSecClass: kSecClassGenericPassword, kSecAttrService: service, kSecAttrAccount: account, kSecUseDataProtectionKeychain: true]
    }

    private func failure(_ status: OSStatus) -> VaultError {
        .Failed(details: SecCopyErrorMessageString(status, nil) as String? ?? "OSStatus \(status)")
    }
}

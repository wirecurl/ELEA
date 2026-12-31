import EleaEngine
import Foundation

/// The tokens of accounts in the keychain.
nonisolated final class KeychainVault: Vault {
    let keychain: Keychain

    init(service: String = "elea.session") { keychain = Keychain(service: service) }

    func load(account: String) throws(VaultError) -> String? {
        do { return try keychain.load(account).flatMap { String(data: $0, encoding: .utf8) } } catch { throw told(error) }
    }

    func save(account: String, secret: String) throws(VaultError) {
        do { try keychain.save(account, Data(secret.utf8)) } catch { throw told(error) }
    }

    func delete(account: String) throws(VaultError) {
        do { try keychain.delete(account) } catch { throw told(error) }
    }

    private func told(_ failure: Keychain.Failure) -> VaultError { .Failed(details: failure.localizedDescription) }
}

import EleaEngine
import Foundation
import Security
import Testing

@testable import Elea

struct KeychainVaultTests {
    private let vault = KeychainVault(service: "elea.tests." + UUID().uuidString)

    @Test func `keeps the last secret of each account until it is told to forget it`() throws {
        #expect(try vault.load(account: "anna") == nil)
        try vault.save(account: "anna", secret: "one")
        try vault.save(account: "anna", secret: "two")
        try vault.save(account: "ben", secret: "three")
        #expect(try vault.load(account: "anna") == "two")

        try vault.delete(account: "anna")
        #expect(try vault.load(account: "anna") == nil)
        #expect(try vault.load(account: "ben") == "three")
        try vault.delete(account: "ben")
        try vault.delete(account: "ben")
    }

    @Test func `secrets are this device's alone, and there from the first unlock on`() throws {
        try vault.save(account: "anna", secret: "one")
        defer { try? vault.delete(account: "anna") }
        let query: [CFString: Any] = [
            kSecClass: kSecClassGenericPassword, kSecAttrService: vault.keychain.service, kSecReturnAttributes: true,
            kSecUseDataProtectionKeychain: true,
        ]
        var found: CFTypeRef?
        #expect(SecItemCopyMatching(query as CFDictionary, &found) == errSecSuccess)
        let item = try #require(found as? [CFString: Any])
        #expect(item[kSecAttrAccessible] as? String == kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly as String)
        #expect(item[kSecAttrSynchronizable] as? Bool != true)
    }
}

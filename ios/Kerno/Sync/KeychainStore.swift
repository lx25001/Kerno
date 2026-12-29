import Foundation
import Security

/// Secure Keychain wrapper for storing the Kerno Sync Bearer Token and E2EE passphrase on iOS.
enum KeychainStore {
    private static let service = "com.lx25001.kerno.ios.sync"
    private static let tokenAccount = "bearer_token"
    private static let e2eeAccount = "e2ee_passphrase"

    @discardableResult
    static func saveToken(_ token: String) -> Bool {
        saveSecret(token, account: tokenAccount)
    }

    static func loadToken() -> String? {
        loadSecret(account: tokenAccount)
    }

    static func deleteToken() {
        deleteSecret(account: tokenAccount)
    }

    @discardableResult
    static func saveE2EEPassphrase(_ passphrase: String) -> Bool {
        saveSecret(passphrase, account: e2eeAccount)
    }

    static func loadE2EEPassphrase() -> String? {
        loadSecret(account: e2eeAccount)
    }

    static func deleteE2EEPassphrase() {
        deleteSecret(account: e2eeAccount)
    }

    private static func saveSecret(_ value: String, account: String) -> Bool {
        let data = Data(value.utf8)
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
        ]
        SecItemDelete(query as CFDictionary)
        var addQuery = query
        addQuery[kSecValueData as String] = data
        addQuery[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        return SecItemAdd(addQuery as CFDictionary, nil) == errSecSuccess
    }

    private static func loadSecret(account: String) -> String? {
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
            kSecReturnData as String: true,
            kSecMatchLimit as String: kSecMatchLimitOne,
        ]
        var result: AnyObject?
        guard SecItemCopyMatching(query as CFDictionary, &result) == errSecSuccess,
              let data = result as? Data,
              let secret = String(data: data, encoding: .utf8),
              !secret.isEmpty else {
            return nil
        }
        return secret
    }

    private static func deleteSecret(account: String) {
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
        ]
        SecItemDelete(query as CFDictionary)
    }
}

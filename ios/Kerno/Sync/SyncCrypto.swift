import CommonCrypto
import CryptoKit
import Foundation
import Security

enum SyncCryptoError: LocalizedError {
    case missingPassphrase
    case keyDerivationFailed
    case corruptedCiphertext
    case decryptionFailed

    var errorDescription: String? {
        switch self {
        case .missingPassphrase:
            return "远端文件已启用端到端加密，请先在设置中填写加密口令"
        case .keyDerivationFailed:
            return "端到端密钥派生失败"
        case .corruptedCiphertext:
            return "加密同步数据损坏或长度异常"
        case .decryptionFailed:
            return "端到端解密失败：加密口令不正确或数据已被篡改"
        }
    }
}

/// Cross-platform E2EE helper wire-compatible with Desktop Rust (`src-tauri/src/sync_crypto.rs`).
/// Format: `KERNO_ENC_V1:` (13 bytes) || 12-byte nonce || AES-256-GCM ciphertext || 16-byte tag.
enum SyncCrypto {
    static let magic = Data("KERNO_ENC_V1:".utf8)
    private static let pbkdf2Salt = Data("kerno-sync-e2ee-v1".utf8)
    private static let pbkdf2Iterations: UInt32 = 100_000

    static func deriveKey(passphrase: String) throws -> SymmetricKey {
        let passwordData = Data(passphrase.utf8)
        var derived = [UInt8](repeating: 0, count: 32)
        let status: Int32 = passwordData.withUnsafeBytes { passPtr in
            pbkdf2Salt.withUnsafeBytes { saltPtr in
                CCKeyDerivationPBKDF(
                    CCPBKDFAlgorithm(kCCPBKDF2),
                    passPtr.baseAddress?.assumingMemoryBound(to: Int8.self),
                    passwordData.count,
                    saltPtr.baseAddress?.assumingMemoryBound(to: UInt8.self),
                    pbkdf2Salt.count,
                    CCPseudoRandomAlgorithm(kCCPRFHmacAlgSHA256),
                    pbkdf2Iterations,
                    &derived,
                    derived.count
                )
            }
        }
        guard status == kCCSuccess else {
            throw SyncCryptoError.keyDerivationFailed
        }
        return SymmetricKey(data: Data(derived))
    }

    static func encrypt(_ plaintext: Data, passphrase: String?) throws -> Data {
        guard let pass = passphrase, !pass.isEmpty else {
            return plaintext
        }
        let key = try deriveKey(passphrase: pass)
        let sealed = try AES.GCM.seal(plaintext, using: key)
        guard let combined = sealed.combined else {
            throw SyncCryptoError.corruptedCiphertext
        }
        var out = Data(capacity: magic.count + combined.count)
        out.append(magic)
        out.append(combined)
        return out
    }

    static func decrypt(_ payload: Data, passphrase: String?) throws -> Data {
        guard payload.starts(with: magic) else {
            return payload
        }
        guard let pass = passphrase, !pass.isEmpty else {
            throw SyncCryptoError.missingPassphrase
        }
        let combined = payload.dropFirst(magic.count)
        guard combined.count >= 28 else {
            throw SyncCryptoError.corruptedCiphertext
        }
        let key = try deriveKey(passphrase: pass)
        do {
            let box = try AES.GCM.SealedBox(combined: combined)
            return try AES.GCM.open(box, using: key)
        } catch {
            throw SyncCryptoError.decryptionFailed
        }
    }

    static func generateNonceHex() -> String {
        var bytes = [UInt8](repeating: 0, count: 16)
        let status = SecRandomCopyBytes(kSecRandomDefault, bytes.count, &bytes)
        if status == errSecSuccess {
            return bytes.map { String(format: "%02x", $0) }.joined()
        }
        return UUID().uuidString.replacingOccurrences(of: "-", with: "").lowercased()
    }
}

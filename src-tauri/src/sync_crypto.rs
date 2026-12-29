use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use ring::pbkdf2;
use ring::rand::{SecureRandom, SystemRandom};
use std::num::NonZeroU32;

/// Cross-platform wire prefix shared by Desktop (Rust `ring`) and iOS (`CryptoKit` + `CommonCrypto`).
/// Wire layout: `KERNO_ENC_V1:` (13 bytes) || 12-byte random nonce || AES-256-GCM ciphertext || 16-byte tag.
pub const E2EE_MAGIC: &[u8] = b"KERNO_ENC_V1:";
const PBKDF2_SALT: &[u8] = b"kerno-sync-e2ee-v1";
const PBKDF2_ITERATIONS: u32 = 100_000;
const NONCE_LEN: usize = 12;

fn derive_key(passphrase: &str) -> Result<LessSafeKey, String> {
    let mut key_bytes = [0u8; 32];
    let iters =
        NonZeroU32::new(PBKDF2_ITERATIONS).ok_or_else(|| "[INTERNAL] 无效迭代次数".to_string())?;
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        iters,
        PBKDF2_SALT,
        passphrase.as_bytes(),
        &mut key_bytes,
    );
    let unbound = UnboundKey::new(&AES_256_GCM, &key_bytes)
        .map_err(|_| "[INTERNAL] 初始化 AES-256-GCM 密钥失败".to_string())?;
    Ok(LessSafeKey::new(unbound))
}

/// Generates a 128-bit cryptographically secure hex nonce for anti-replay headers.
pub fn generate_nonce_hex() -> String {
    let rng = SystemRandom::new();
    let mut buf = [0u8; 16];
    if rng.fill(&mut buf).is_err() {
        // Fallback only if OS CSPRNG unexpectedly fails
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        return format!("{t:032x}");
    }
    buf.iter().map(|b| format!("{b:02x}")).collect()
}

/// Encrypts plaintext using AES-256-GCM with a random 96-bit nonce and `KERNO_ENC_V1:` wire header.
pub fn encrypt_payload(plaintext: &[u8], passphrase: &str) -> Result<Vec<u8>, String> {
    if passphrase.is_empty() {
        return Ok(plaintext.to_vec());
    }
    let key = derive_key(passphrase)?;
    let rng = SystemRandom::new();
    let mut nonce_bytes = [0u8; NONCE_LEN];
    rng.fill(&mut nonce_bytes)
        .map_err(|_| "[INTERNAL] 生成加密随机数失败".to_string())?;
    let nonce = Nonce::assume_unique_for_key(nonce_bytes);

    let mut in_out = plaintext.to_vec();
    key.seal_in_place_append_tag(nonce, Aad::empty(), &mut in_out)
        .map_err(|_| "[INTERNAL] 端到端加密失败".to_string())?;

    let mut out = Vec::with_capacity(E2EE_MAGIC.len() + NONCE_LEN + in_out.len());
    out.extend_from_slice(E2EE_MAGIC);
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&in_out);
    Ok(out)
}

/// Decrypts a `KERNO_ENC_V1:` payload. Non-encrypted legacy payloads pass through unchanged.
pub fn decrypt_payload(payload: &[u8], passphrase: &str) -> Result<Vec<u8>, String> {
    if !payload.starts_with(E2EE_MAGIC) {
        return Ok(payload.to_vec());
    }
    if passphrase.is_empty() {
        return Err(
            "[UNAUTHORIZED] 远端文件已启用端到端加密，请先在 Kerno Sync 中配置加密口令".into(),
        );
    }
    let rest = &payload[E2EE_MAGIC.len()..];
    if rest.len() < NONCE_LEN + 16 {
        return Err("[CORRUPT_DATA] 加密同步载荷长度异常".into());
    }
    let mut nonce_bytes = [0u8; NONCE_LEN];
    nonce_bytes.copy_from_slice(&rest[..NONCE_LEN]);
    let nonce = Nonce::assume_unique_for_key(nonce_bytes);

    let key = derive_key(passphrase)?;
    let mut in_out = rest[NONCE_LEN..].to_vec();
    let plain = key
        .open_in_place(nonce, Aad::empty(), &mut in_out)
        .map_err(|_| "[UNAUTHORIZED] 端到端解密失败：加密口令不正确或数据已被篡改".to_string())?;
    Ok(plain.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_encrypt_and_decrypt_text_and_binary() {
        let secret = "kerno-strong-passphrase-2026!";
        let text = "# Kerno E2EE 笔记\n\n跨平台 macOS ↔ iOS 零知识加密同步。".as_bytes();
        let enc = encrypt_payload(text, secret).unwrap();
        assert!(enc.starts_with(E2EE_MAGIC));
        assert_ne!(enc, text);
        // Same plaintext produces different ciphertext due to random nonce
        let enc2 = encrypt_payload(text, secret).unwrap();
        assert_ne!(enc, enc2);

        let dec = decrypt_payload(&enc, secret).unwrap();
        assert_eq!(dec, text);

        // Binary payload (e.g. PNG header + arbitrary bytes)
        let binary: Vec<u8> = (0u8..=255).cycle().take(4096).collect();
        let enc_bin = encrypt_payload(&binary, secret).unwrap();
        assert_eq!(decrypt_payload(&enc_bin, secret).unwrap(), binary);
    }

    #[test]
    fn rejects_wrong_passphrase_and_tampered_ciphertext() {
        let enc = encrypt_payload(b"top secret note", "correct-horse").unwrap();
        assert!(decrypt_payload(&enc, "wrong-horse").is_err());
        assert!(decrypt_payload(&enc, "").is_err());

        let mut tampered = enc.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 0x01;
        assert!(decrypt_payload(&tampered, "correct-horse").is_err());
    }

    #[test]
    fn plaintext_passthrough_when_unencrypted() {
        let plain = b"# Unencrypted Markdown";
        assert_eq!(decrypt_payload(plain, "").unwrap(), plain);
        assert_eq!(decrypt_payload(plain, "any-pass").unwrap(), plain);
    }

    #[test]
    fn generates_unique_hex_nonces() {
        let n1 = generate_nonce_hex();
        let n2 = generate_nonce_hex();
        assert_eq!(n1.len(), 32);
        assert_ne!(n1, n2);
    }

    #[test]
    fn decrypts_real_ios_cryptokit_ciphertext_vector() {
        use base64::Engine;
        // Generated directly on macOS/iOS via Swift CommonCrypto PBKDF2 + CryptoKit AES.GCM
        let swift_wire = base64::engine::general_purpose::STANDARD
            .decode("S0VSTk9fRU5DX1YxOrlisT2VhlQPSEYID4Vc2nbzvteTMg2Vfot80f/55HEVkSZUgrAmIoT/MC+q+j/+r0Ftzgxp/2XV9t0Ih+mTgAUzomz9")
            .unwrap();
        let plain = decrypt_payload(&swift_wire, "kerno-interop-pass-2026").unwrap();
        assert_eq!(
            String::from_utf8(plain).unwrap(),
            "Hello from iOS -> macOS Kerno Sync E2EE!"
        );
    }
}

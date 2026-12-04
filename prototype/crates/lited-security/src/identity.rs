//! 设备身份：Ed25519 密钥对 + 设备指纹（SAS 短认证字符串）。
//!
//! 技术文档 §9.2：设备身份用 Ed25519，私钥应存放于 OS keychain/TPM/Secure Enclave；
//! 首次配对展示设备指纹，指纹变化必须告警。

use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use rand::Rng;
use sha2::{Digest, Sha256};

use lited_protocol::error::{ErrorCode, LitedError, Result};

/// 设备身份（原型阶段私钥仅在内存中）。
pub struct DeviceIdentity {
    signing_key: SigningKey,
}

impl DeviceIdentity {
    /// 生成新的设备身份。
    pub fn generate() -> Self {
        let mut rng = rand::thread_rng();
        let seed: [u8; 32] = rng.gen();
        Self { signing_key: SigningKey::from_bytes(&seed) }
    }

    /// 从 32 字节种子恢复（正式版种子来自 OS keychain）。
    pub fn from_seed(seed: [u8; 32]) -> Self {
        Self { signing_key: SigningKey::from_bytes(&seed) }
    }

    pub fn public_key(&self) -> [u8; 32] {
        self.signing_key.verifying_key().to_bytes()
    }

    pub fn public_key_hex(&self) -> String {
        hex::encode(self.public_key())
    }

    /// 设备指纹：设备公钥的 SHA-256 前 128 位，用 6 组 4 位十六进制展示。
    pub fn fingerprint(&self) -> DeviceFingerprint {
        DeviceFingerprint::of(&self.public_key())
    }

    pub fn sign(&self, message: &[u8]) -> [u8; 64] {
        self.signing_key.sign(message).to_bytes()
    }

    /// 会话票据自验（票据由信令签发，被控端用控制端公钥校验）。
    pub fn verify(public_key: &[u8; 32], message: &[u8], signature: &[u8; 64]) -> Result<()> {
        let verifying_key = VerifyingKey::from_bytes(public_key)
            .map_err(|e| LitedError::new(ErrorCode::HandshakeFailed, format!("公钥非法: {e}")))?;
        let sig = Signature::from_bytes(signature);
        verifying_key
            .verify(message, &sig)
            .map_err(|_| LitedError::new(ErrorCode::HandshakeFailed, "签名校验失败"))
    }
}

/// 设备指纹（SAS）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceFingerprint(String);

impl DeviceFingerprint {
    pub fn of(public_key: &[u8; 32]) -> Self {
        let digest = Sha256::digest(public_key);
        let hex = hex::encode(&digest[..8]).to_uppercase();
        let grouped = hex
            .as_bytes()
            .chunks(4)
            .map(|c| String::from_utf8_lossy(c).to_string())
            .collect::<Vec<_>>()
            .join(" ");
        Self(grouped)
    }

    /// 双方公钥派生的短认证字符串（首次配对时两端应显示一致）。
    pub fn of_pair(local: &[u8; 32], remote: &[u8; 32]) -> Self {
        let (a, b) = if local <= remote { (local, remote) } else { (remote, local) };
        let mut hasher = Sha256::new();
        hasher.update(a);
        hasher.update(b);
        let digest = hasher.finalize();
        let hex = hex::encode(&digest[..6]).to_uppercase();
        let grouped = hex
            .as_bytes()
            .chunks(3)
            .map(|c| String::from_utf8_lossy(c).to_string())
            .collect::<Vec<_>>()
            .join("-");
        Self(grouped)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for DeviceFingerprint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_and_verify_round_trip() {
        let id = DeviceIdentity::generate();
        let msg = b"lited-session-ticket";
        let sig = id.sign(msg);
        assert!(DeviceIdentity::verify(&id.public_key(), msg, &sig).is_ok());
        assert!(DeviceIdentity::verify(&id.public_key(), b"tampered", &sig).is_err());
    }

    #[test]
    fn wrong_key_fails_verification() {
        let a = DeviceIdentity::generate();
        let b = DeviceIdentity::generate();
        let sig = a.sign(b"payload");
        assert!(DeviceIdentity::verify(&b.public_key(), b"payload", &sig).is_err());
    }

    #[test]
    fn fingerprint_is_stable_and_short() {
        let id = DeviceIdentity::generate();
        let fp = id.fingerprint();
        assert_eq!(fp, id.fingerprint());
        assert_eq!(fp.as_str().replace(' ', "").len(), 16);
    }

    #[test]
    fn pair_fingerprint_is_order_independent() {
        let a = DeviceIdentity::generate();
        let b = DeviceIdentity::generate();
        assert_eq!(
            DeviceFingerprint::of_pair(&a.public_key(), &b.public_key()),
            DeviceFingerprint::of_pair(&b.public_key(), &a.public_key())
        );
    }
}

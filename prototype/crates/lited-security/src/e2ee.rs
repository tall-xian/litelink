//! 会话级端到端加密（E2EE）。
//!
//! 技术文档 §9.3 的密钥流程：
//! ```text
//! 双方各生成 X25519 临时密钥
//!  → 交换公钥（经 QUIC TLS 1.3 保护）
//!  → ECDH → HKDF → 会话主密钥
//!  → 派生 video/input/file 子密钥
//!  → AES-256-GCM / ChaCha20-Poly1305
//! ```
//! 本模块实现"ECDH → HKDF → 双向子密钥 → AES-256-GCM 帧加密"这一段，
//! 保证中继节点即使是 TURN 也无法解密（中继零知识）。

use aes_gcm::aead::{Aead, Payload};
use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
use hkdf::Hkdf;
use rand::Rng;
use sha2::{Digest, Sha256};
use x25519_dalek::{PublicKey, StaticSecret};

use lited_protocol::error::{ErrorCode, LitedError, Result};

const INFO_C2S: &[u8] = b"lited/session/v1/c2s";
const INFO_S2C: &[u8] = b"lited/session/v1/s2c";

/// 会话语义角色，决定收/发子密钥的方向。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// 控制端
    Controller,
    /// 被控端
    Controlled,
}

/// 一次性 X25519 密钥对（会话结束即丢弃，不落盘）。
pub struct EphemeralKeyPair {
    secret: StaticSecret,
    public: PublicKey,
}

impl EphemeralKeyPair {
    pub fn generate() -> Self {
        let mut rng = rand::thread_rng();
        let bytes: [u8; 32] = rng.gen();
        let secret = StaticSecret::from(bytes);
        let public = PublicKey::from(&secret);
        Self { secret, public }
    }

    pub fn public_key(&self) -> [u8; 32] {
        self.public.to_bytes()
    }

    pub fn public_key_hex(&self) -> String {
        hex::encode(self.public_key())
    }

    /// 完成 ECDH 并派生双向会话子密钥。
    ///
    /// `session_id` 与双方公钥一起作为 HKDF salt（transcript），使不同会话、
    /// 不同对端派生出的密钥互不相同。
    pub fn derive_session(
        &self,
        peer_public: &[u8; 32],
        session_id: &str,
        role: Role,
    ) -> Result<SessionKeys> {
        let peer = PublicKey::from(*peer_public);
        let shared = self.secret.diffie_hellman(&peer);
        if !shared.was_contributory() {
            return Err(LitedError::new(
                ErrorCode::CryptoFailed,
                "ECDH 结果为全零（低阶公钥攻击）",
            ));
        }

        let mut salt_hasher = Sha256::new();
        salt_hasher.update(session_id.as_bytes());
        let (a, b) = {
            let mine = self.public_key();
            if mine <= *peer_public { (mine, *peer_public) } else { (*peer_public, mine) }
        };
        salt_hasher.update(a);
        salt_hasher.update(b);
        let salt = salt_hasher.finalize();

        let hkdf = Hkdf::<Sha256>::new(Some(&salt), shared.as_bytes());
        let mut k_c2s = [0u8; 32];
        let mut k_s2c = [0u8; 32];
        hkdf.expand(INFO_C2S, &mut k_c2s)
            .map_err(|_| LitedError::new(ErrorCode::CryptoFailed, "HKDF expand c2s 失败"))?;
        hkdf.expand(INFO_S2C, &mut k_s2c)
            .map_err(|_| LitedError::new(ErrorCode::CryptoFailed, "HKDF expand s2c 失败"))?;

        let (send_key, recv_key) = match role {
            Role::Controller => (k_c2s, k_s2c),
            Role::Controlled => (k_s2c, k_c2s),
        };

        Ok(SessionKeys { send_key, recv_key, sealed_bytes: 0, sealed_frames: 0 })
    }
}

/// 单个方向的 AES-256-GCM 密钥，附带使用量统计用于密钥轮换。
pub struct SessionKeys {
    send_key: [u8; 32],
    recv_key: [u8; 32],
    sealed_bytes: u64,
    sealed_frames: u64,
}

impl SessionKeys {
    /// 每加密 4 GiB 或 2^24 帧后应重新协商（技术文档 §9.3「按字节数/时间轮换」）。
    pub const ROTATE_AFTER_BYTES: u64 = 4 * 1024 * 1024 * 1024;
    pub const ROTATE_AFTER_FRAMES: u64 = 1 << 24;

    pub fn sealed_bytes(&self) -> u64 {
        self.sealed_bytes
    }

    pub fn should_rotate(&self) -> bool {
        self.sealed_bytes >= Self::ROTATE_AFTER_BYTES
            || self.sealed_frames >= Self::ROTATE_AFTER_FRAMES
    }

    /// 加密一条消息；`seq` 必须单向单调递增，保证 GCM nonce 不重复。
    pub fn seal(&mut self, seq: u64, aad: &[u8], plaintext: &[u8]) -> Result<Vec<u8>> {
        let cipher = Aes256Gcm::new_from_slice(&self.send_key)
            .map_err(|_| LitedError::new(ErrorCode::CryptoFailed, "AES-256 密钥长度非法"))?;
        let nonce = nonce_for(seq);
        let out = cipher
            .encrypt(Nonce::from_slice(&nonce), Payload { msg: plaintext, aad })
            .map_err(|_| LitedError::new(ErrorCode::CryptoFailed, "加密失败"))?;
        self.sealed_bytes += out.len() as u64;
        self.sealed_frames += 1;
        Ok(out)
    }

    /// 解密一条消息；`seq` 必须与发送端一致（乱序由上层按通道语义处理）。
    pub fn open(&self, seq: u64, aad: &[u8], ciphertext: &[u8]) -> Result<Vec<u8>> {
        let cipher = Aes256Gcm::new_from_slice(&self.recv_key)
            .map_err(|_| LitedError::new(ErrorCode::CryptoFailed, "AES-256 密钥长度非法"))?;
        let nonce = nonce_for(seq);
        cipher
            .decrypt(Nonce::from_slice(&nonce), Payload { msg: ciphertext, aad })
            .map_err(|_| LitedError::new(ErrorCode::CryptoFailed, "解密失败（密钥不匹配或数据被篡改）"))
    }
}

/// 64 位序列号直接作为 96 位 nonce 的低 64 位，高 32 位为零。
fn nonce_for(seq: u64) -> [u8; 12] {
    let mut nonce = [0u8; 12];
    nonce[4..].copy_from_slice(&seq.to_be_bytes());
    nonce
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(session: &str) -> (SessionKeys, SessionKeys) {
        let a = EphemeralKeyPair::generate();
        let b = EphemeralKeyPair::generate();
        let ka = a.derive_session(&b.public_key(), session, Role::Controller).unwrap();
        let kb = b.derive_session(&a.public_key(), session, Role::Controlled).unwrap();
        (ka, kb)
    }

    #[test]
    fn both_sides_derive_matching_keys() {
        let (mut ctrl, mut ctl) = pair("sess-1");
        let ct = ctrl.seal(1, b"video", b"frame-payload").unwrap();
        let pt = ctl.open(1, b"video", &ct).unwrap();
        assert_eq!(pt, b"frame-payload");

        let ct2 = ctl.seal(1, b"control", b"ack").unwrap();
        assert_eq!(ctrl.open(1, b"control", &ct2).unwrap(), b"ack");
    }

    #[test]
    fn tampered_ciphertext_is_rejected() {
        let (mut ctrl, ctl) = pair("sess-2");
        let mut ct = ctrl.seal(7, b"aad", b"payload-1234").unwrap();
        let last = ct.len() - 1;
        ct[last] ^= 0xFF;
        assert_eq!(ctl.open(7, b"aad", &ct).unwrap_err().code, ErrorCode::CryptoFailed);
    }

    #[test]
    fn wrong_aad_is_rejected() {
        let (mut ctrl, ctl) = pair("sess-3");
        let ct = ctrl.seal(3, b"video", b"x").unwrap();
        assert!(ctl.open(3, b"file", &ct).is_err());
    }

    #[test]
    fn different_sessions_produce_different_keys() {
        let (mut ctrl, ctl) = pair("sess-4");
        let ct = ctrl.seal(1, b"", b"data").unwrap();
        // 用另一条会话的密钥解密必须失败
        let (_c2, other_ctl) = pair("sess-5");
        assert!(other_ctl.open(1, b"", &ct).is_err());
        // 而同会话成功
        assert!(ctl.open(1, b"", &ct).is_ok());
    }

    #[test]
    fn rotation_threshold_is_reported() {
        let (mut ctrl, _ctl) = pair("sess-6");
        assert!(!ctrl.should_rotate());
        for i in 0..10 {
            ctrl.seal(i, b"", b"payload").unwrap();
        }
        assert_eq!(ctrl.sealed_bytes(), 10 * (7 + 16)); // 明文 7 字节 + GCM tag 16 字节
        assert!(!ctrl.should_rotate());
    }
}

//! 连接密码：临时密码、固定密码、失败限流。
//!
//! 产品文档 §4.1：临时密码 6 位随机、默认开启、可刷新；固定密码 ≥8 位需强度校验；
//! **连续 5 次失败锁定 5 分钟**。
//!
//! 正式版要求 PAKE（技术文档 §9.2），原型用"加盐迭代 KDF + 常量时间比较"代替，
//! 见 crate 级文档的边界说明。

use rand::Rng;
use sha2::{Digest, Sha256};

use lited_protocol::error::{ErrorCode, LitedError};

/// 认证相关错误。
#[derive(Debug, thiserror::Error)]
pub enum AuthError {
    #[error("尝试次数过多，请 {retry_after_s} 秒后再试")]
    Locked { retry_after_s: u64 },
    #[error("密码不正确，剩余 {remaining} 次机会")]
    Mismatch { remaining: u32 },
    #[error("密码强度不足：{0}")]
    WeakPassword(String),
}

impl From<AuthError> for LitedError {
    fn from(e: AuthError) -> Self {
        match e {
            AuthError::Locked { .. } => LitedError::new(ErrorCode::LockedOut, e.to_string()),
            AuthError::Mismatch { .. } => LitedError::new(ErrorCode::WrongPassword, e.to_string()),
            AuthError::WeakPassword(msg) => {
                LitedError::new(ErrorCode::EntitlementDenied, msg)
            }
        }
    }
}

/// 临时密码：6 位，去除易混淆字符（0/O/1/I）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TempPassword(String);

impl TempPassword {
    const ALPHABET: &'static [u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    pub const LENGTH: usize = 6;

    pub fn generate() -> Self {
        let mut rng = rand::thread_rng();
        let chars: Vec<char> = (0..Self::LENGTH)
            .map(|_| {
                let idx = rng.gen_range(0..Self::ALPHABET.len());
                Self::ALPHABET[idx] as char
            })
            .collect();
        Self(chars.into_iter().collect())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// 校验用户输入：忽略空格与连字符、大小写不敏感（产品文档：粘贴自动去空格）。
    pub fn accepts(&self, input: &str) -> bool {
        let normalized: String = input
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .map(|c| c.to_ascii_uppercase())
            .collect();
        constant_time_eq(normalized.as_bytes(), self.0.as_bytes())
    }
}

impl std::fmt::Display for TempPassword {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// 固定密码强度评估结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasswordStrength {
    /// 0–4
    pub score: u8,
    pub acceptable: bool,
    pub problems: Vec<String>,
}

impl PasswordStrength {
    pub fn label(&self) -> &'static str {
        match self.score {
            0 | 1 => "弱",
            2 => "一般",
            3 => "强",
            _ => "很强",
        }
    }
}

/// 固定密码：≥8 位、至少 2 类字符。
#[derive(Debug, Clone)]
pub struct FixedPassword {
    salt: [u8; 16],
    verifier: [u8; 32],
}

impl FixedPassword {
    const MIN_LEN: usize = 8;
    const ITERATIONS: u32 = 20_000;

    pub fn set(password: &str) -> Result<Self, AuthError> {
        let strength = Self::evaluate(password);
        if !strength.acceptable {
            return Err(AuthError::WeakPassword(strength.problems.join("；")));
        }
        let mut rng = rand::thread_rng();
        let salt: [u8; 16] = rng.gen();
        let verifier = derive(password, &salt, Self::ITERATIONS);
        Ok(Self { salt, verifier })
    }

    pub fn verify(&self, input: &str) -> bool {
        let candidate = derive(input, &self.salt, Self::ITERATIONS);
        constant_time_eq(&candidate, &self.verifier)
    }

    pub fn evaluate(password: &str) -> PasswordStrength {
        let mut problems = Vec::new();
        if password.chars().count() < Self::MIN_LEN {
            problems.push(format!("至少 {} 位", Self::MIN_LEN));
        }
        let classes = [
            password.chars().any(|c| c.is_ascii_lowercase()),
            password.chars().any(|c| c.is_ascii_uppercase()),
            password.chars().any(|c| c.is_ascii_digit()),
            password.chars().any(|c| !c.is_ascii_alphanumeric()),
        ]
        .into_iter()
        .filter(|x| *x)
        .count();
        if classes < 2 {
            problems.push("需包含大小写字母、数字或符号中的至少两类".into());
        }

        let length_bonus = if password.chars().count() >= 12 { 2 } else { 1 };
        let score = ((classes as u8).min(2) + length_bonus).min(4);
        PasswordStrength { score, acceptable: problems.is_empty(), problems }
    }
}

/// 失败限流：连续 5 次失败锁定 5 分钟（产品文档 §4.1）。
#[derive(Debug, Clone)]
pub struct AttemptGuard {
    max_attempts: u32,
    lock_ms: u64,
    failures: u32,
    locked_until_ms: Option<u64>,
}

impl Default for AttemptGuard {
    fn default() -> Self {
        Self { max_attempts: 5, lock_ms: 5 * 60 * 1000, failures: 0, locked_until_ms: None }
    }
}

impl AttemptGuard {
    pub fn new(max_attempts: u32, lock_ms: u64) -> Self {
        Self { max_attempts, lock_ms, failures: 0, locked_until_ms: None }
    }

    pub fn is_locked(&self, now_ms: u64) -> bool {
        matches!(self.locked_until_ms, Some(until) if now_ms < until)
    }

    pub fn locked_until_ms(&self) -> Option<u64> {
        self.locked_until_ms
    }

    pub fn remaining_attempts(&self) -> u32 {
        self.max_attempts.saturating_sub(self.failures)
    }

    /// 校验前置检查：锁定中直接拒绝。
    pub fn check(&mut self, now_ms: u64) -> Result<(), AuthError> {
        if let Some(until) = self.locked_until_ms {
            if now_ms < until {
                return Err(AuthError::Locked { retry_after_s: (until - now_ms).div_ceil(1000) });
            }
            // 锁定期已过，自动清零
            self.locked_until_ms = None;
            self.failures = 0;
        }
        Ok(())
    }

    /// 记录一次失败；达到阈值则锁定。
    pub fn record_failure(&mut self, now_ms: u64) -> Result<(), AuthError> {
        self.failures += 1;
        if self.failures >= self.max_attempts {
            let until = now_ms + self.lock_ms;
            self.locked_until_ms = Some(until);
            self.failures = 0;
            return Err(AuthError::Locked { retry_after_s: self.lock_ms / 1000 });
        }
        Err(AuthError::Mismatch { remaining: self.remaining_attempts() })
    }

    pub fn record_success(&mut self) {
        self.failures = 0;
        self.locked_until_ms = None;
    }
}

/// 原型 KDF：加盐迭代 SHA-256（正式版替换为 Argon2id）。
fn derive(password: &str, salt: &[u8], iterations: u32) -> [u8; 32] {
    let mut block = Vec::with_capacity(salt.len() + password.len() + 4);
    block.extend_from_slice(salt);
    block.extend_from_slice(password.as_bytes());
    block.extend_from_slice(&0u32.to_be_bytes());
    let mut out: [u8; 32] = Sha256::digest(&block).into();
    for i in 1..iterations {
        let mut next = Vec::with_capacity(32 + salt.len() + 4);
        next.extend_from_slice(&out);
        next.extend_from_slice(salt);
        next.extend_from_slice(&i.to_be_bytes());
        out = Sha256::digest(&next).into();
    }
    out
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temp_password_format_and_match() {
        let pw = TempPassword::generate();
        assert_eq!(pw.as_str().len(), 6);
        assert!(pw.as_str().chars().all(|c| TempPassword::ALPHABET.contains(&(c as u8))));
        assert!(pw.accepts(pw.as_str()));
        assert!(pw.accepts(&pw.as_str().to_lowercase()));
        assert!(pw.accepts(&format!(" {}", pw.as_str())));
        assert!(!pw.accepts("ZZZZZZ") || pw.as_str() == "ZZZZZZ");
    }

    #[test]
    fn temp_password_rejects_wrong_input() {
        let pw = TempPassword("8K2F9Q".into());
        assert!(pw.accepts("8k2f9q"));
        assert!(pw.accepts("8k2-f9q"));
        assert!(!pw.accepts("8K2F9X"));
        assert!(!pw.accepts(""));
    }

    #[test]
    fn fixed_password_strength_rules() {
        assert!(!FixedPassword::evaluate("123456").acceptable);
        assert!(!FixedPassword::evaluate("abcdefgh").acceptable);
        assert!(FixedPassword::evaluate("Lited2026!").acceptable);
        assert_eq!(FixedPassword::evaluate("Lited2026!").score, 3);
        assert_eq!(FixedPassword::evaluate("LitedLink-2026!").score, 4);
    }

    #[test]
    fn fixed_password_verify_and_reject() {
        let fp = FixedPassword::set("Lited2026!").unwrap();
        assert!(fp.verify("Lited2026!"));
        assert!(!fp.verify("Lited2026?"));
        assert!(!fp.verify(""));
    }

    #[test]
    fn weak_password_is_rejected_at_set_time() {
        assert!(FixedPassword::set("123").is_err());
    }

    #[test]
    fn locks_after_five_failures_for_five_minutes() {
        let mut guard = AttemptGuard::default();
        let t0 = 1_000_000u64;
        for i in 0..4 {
            let err = guard.record_failure(t0).unwrap_err();
            assert!(matches!(err, AuthError::Mismatch { remaining } if remaining == 4 - i));
        }
        // 第 5 次失败触发锁定
        let err = guard.record_failure(t0).unwrap_err();
        assert!(matches!(err, AuthError::Locked { retry_after_s: 300 }));
        assert!(guard.is_locked(t0 + 1_000));
        assert!(guard.check(t0 + 1_000).is_err());
        // 5 分钟后解锁
        assert!(!guard.is_locked(t0 + 5 * 60 * 1000));
        assert!(guard.check(t0 + 5 * 60 * 1000).is_ok());
    }

    #[test]
    fn success_resets_failure_counter() {
        let mut guard = AttemptGuard::default();
        let t0 = 0u64;
        guard.record_failure(t0).unwrap_err();
        guard.record_failure(t0).unwrap_err();
        guard.record_success();
        assert_eq!(guard.remaining_attempts(), 5);
        assert!(guard.check(t0).is_ok());
    }
}

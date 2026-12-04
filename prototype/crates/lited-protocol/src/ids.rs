//! 设备 ID 与连接码。
//!
//! 技术文档 §8.4 要求「设备 ID 与连接码分离：连接码可轮换，设备 ID 稳定」。
//! 原型阶段两者都是 9 位数字（产品文档 §4.1），因此共用 [`NineDigitCode`]，
//! 但用不同的 newtype 保证类型安全，避免把连接码误传给需要设备 ID 的接口。

use std::fmt;

use rand::Rng;
use serde::{Deserialize, Serialize};

use crate::error::{ErrorCode, LitedError, Result};

/// 9 位纯数字标识（`100_000_000`..=`999_999_999`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NineDigitCode(u32);

impl NineDigitCode {
    pub const MIN: u32 = 100_000_000;
    pub const MAX: u32 = 999_999_999;

    /// 解析用户输入。容忍空格、连字符与全角数字（粘贴场景）。
    pub fn parse(raw: &str) -> Result<Self> {
        let normalized = normalize_digits(raw);
        if normalized.len() != 9 {
            return Err(LitedError::new(
                ErrorCode::InvalidConnectionCode,
                format!("期望 9 位数字，实际 {} 位", normalized.len()),
            ));
        }
        let value: u32 = normalized.parse().map_err(|_| {
            LitedError::new(ErrorCode::InvalidConnectionCode, "包含非数字字符")
        })?;
        if !(Self::MIN..=Self::MAX).contains(&value) {
            return Err(LitedError::new(
                ErrorCode::InvalidConnectionCode,
                "首位不能为 0",
            ));
        }
        Ok(Self(value))
    }

    pub fn from_u32(value: u32) -> Result<Self> {
        if !(Self::MIN..=Self::MAX).contains(&value) {
            return Err(LitedError::new(
                ErrorCode::InvalidConnectionCode,
                "超出 9 位数字范围",
            ));
        }
        Ok(Self(value))
    }

    /// 随机生成一个合法标识。
    pub fn generate() -> Self {
        let mut rng = rand::thread_rng();
        Self(rng.gen_range(Self::MIN..=Self::MAX))
    }

    pub fn digits(&self) -> u32 {
        self.0
    }

    /// 无分隔的 9 位字符串。
    pub fn compact(&self) -> String {
        self.0.to_string()
    }

    /// 按 3-3-3 分组，用于展示（产品文档 §6.3：自动分组 3-3-3）。
    pub fn grouped(&self) -> String {
        let s = self.compact();
        format!("{} {} {}", &s[0..3], &s[3..6], &s[6..9])
    }
}

impl fmt::Display for NineDigitCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.grouped())
    }
}

impl Serialize for NineDigitCode {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(&self.compact())
    }
}

impl<'de> Deserialize<'de> for NineDigitCode {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        let raw = String::deserialize(d)?;
        NineDigitCode::parse(&raw).map_err(serde::de::Error::custom)
    }
}

/// 稳定的设备标识。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct DeviceId(NineDigitCode);

impl DeviceId {
    pub fn parse(raw: &str) -> Result<Self> {
        Ok(Self(NineDigitCode::parse(raw)?))
    }
    pub fn generate() -> Self {
        Self(NineDigitCode::generate())
    }
    pub fn code(&self) -> NineDigitCode {
        self.0
    }
}

impl fmt::Display for DeviceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// 一次连接的会话标识（短时效，不落盘）。
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SessionId(String);

impl SessionId {
    pub fn generate() -> Self {
        let mut rng = rand::thread_rng();
        let bytes: [u8; 16] = rng.gen();
        Self(bytes.iter().map(|b| format!("{b:02x}")).collect())
    }

    pub fn parse(raw: impl Into<String>) -> Self {
        Self(raw.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for SessionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// 只保留数字，并把全角数字折叠为半角。
fn normalize_digits(raw: &str) -> String {
    raw.chars()
        .filter_map(|c| match c {
            '0'..='9' => Some(c),
            '\u{FF10}'..='\u{FF19}' => char::from_u32(c as u32 - 0xFF10 + '0' as u32),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_grouped_and_dashed_input() {
        for raw in ["123456789", "123 456 789", "123-456-789", " 123456789 "] {
            let code = NineDigitCode::parse(raw).unwrap();
            assert_eq!(code.digits(), 123_456_789);
            assert_eq!(code.grouped(), "123 456 789");
        }
    }

    #[test]
    fn rejects_wrong_length_or_leading_zero() {
        assert_eq!(
            NineDigitCode::parse("1234").unwrap_err().code,
            ErrorCode::InvalidConnectionCode
        );
        // 输入含字母时会被过滤成 9 位，"12345678a" -> 8 位 -> 仍然非法
        assert_eq!(
            NineDigitCode::parse("12345678a").unwrap_err().code,
            ErrorCode::InvalidConnectionCode
        );
        assert_eq!(
            NineDigitCode::parse("023456789").unwrap_err().code,
            ErrorCode::InvalidConnectionCode
        );
    }

    #[test]
    fn accepts_fullwidth_digits() {
        let code = NineDigitCode::parse("１２３４５６７８９").unwrap();
        assert_eq!(code.digits(), 123_456_789);
    }

    #[test]
    fn generated_code_is_always_valid() {
        for _ in 0..64 {
            let code = NineDigitCode::generate();
            assert!(NineDigitCode::parse(&code.compact()).is_ok());
        }
    }

    #[test]
    fn code_round_trips_through_json() {
        let code = NineDigitCode::from_u32(728_431_906).unwrap();
        let json = serde_json::to_string(&code).unwrap();
        assert_eq!(json, "\"728431906\"");
        let back: NineDigitCode = serde_json::from_str(&json).unwrap();
        assert_eq!(back, code);
    }
}

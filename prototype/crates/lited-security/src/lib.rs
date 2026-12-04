//! # lited-security
//!
//! 轻联 LiteLink 安全模块：设备身份、会话级 E2EE、连接密码与限流、审计哈希链。
//! 对应技术文档 §9（安全架构）。
//!
//! ## 与原型的边界
//!
//! - **已实现（真实密码学）**：Ed25519 设备身份与设备指纹、X25519 ECDH +
//!   HKDF-SHA256 会话密钥派生、AES-256-GCM 帧加密、SHA-256 审计哈希链、
//!   临时密码生成/校验、失败锁定。
//! - **原型替代（需在正式版替换）**：正式方案要求 PAKE（文档 §9.2），
//!   原型用"加盐迭代 KDF + 常量时间比较"代替，并把口令验证放在数据面完成；
//!   正式版应替换为 SRP-6a 或 OPAQUE，保证口令永不离开设备。

pub mod audit;
pub mod auth;
pub mod e2ee;
pub mod identity;

pub use audit::{AuditChain, AuditChainError};
pub use auth::{AuthError, AttemptGuard, FixedPassword, PasswordStrength, TempPassword};
pub use e2ee::{EphemeralKeyPair, Role, SessionKeys};
pub use identity::{DeviceFingerprint, DeviceIdentity};

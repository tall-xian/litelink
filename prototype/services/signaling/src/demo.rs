//! 会话织物（被控端）。
//!
//! 实现已上移到 [`lited_core::fabric`]，让信令服务、`sessiond` 与桌面客户端
//! 共用同一套会话逻辑。本模块仅保留转发，保持既有调用路径不变。

pub use lited_core::fabric::*;

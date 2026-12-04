//! 错误码与统一错误类型。
//!
//! 错误码直接对齐产品文档 §4.1「异常流程」表格，保证 UI 可以给用户
//! "可执行的原因和下一步"（产品原则 1：一次连上）。

use serde::{Deserialize, Serialize};

/// 可枚举、可本地化的错误码。UI 依据它决定展示哪一张"下一步卡片"。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// 连接码不存在或格式错误
    InvalidConnectionCode,
    /// 设备离线
    DeviceOffline,
    /// 设备未注册
    DeviceNotFound,
    /// 密码错误
    WrongPassword,
    /// 连续失败被锁定
    LockedOut,
    /// 被控端拒绝
    RejectedByPeer,
    /// 仅中继可用（不是错误，是降级通知）
    RelayOnly,
    /// 打洞失败
    PunchFailed,
    /// QUIC/TLS 握手失败
    HandshakeFailed,
    /// 加密协商失败
    CryptoFailed,
    /// 网络中断
    NetworkInterrupted,
    /// 版本不兼容
    VersionIncompatible,
    /// 权限缺失（macOS 屏幕录制 / 辅助功能）
    PermissionMissing,
    /// 采集失败或黑屏
    CaptureFailed,
    /// 编码器不可用
    EncoderUnavailable,
    /// 权益不允许（例如免费档尝试 60fps）
    EntitlementDenied,
    /// 超时
    Timeout,
    /// 内部错误
    Internal,
}

impl ErrorCode {
    /// 面向用户的一句话原因（文案原则：说人话，不写 ICE 候选收集失败）。
    pub fn user_message(&self) -> &'static str {
        match self {
            ErrorCode::InvalidConnectionCode => "连接码不正确，请检查后重新输入",
            ErrorCode::DeviceOffline => "对方设备当前离线",
            ErrorCode::DeviceNotFound => "没有找到这台设备",
            ErrorCode::WrongPassword => "密码错误",
            ErrorCode::LockedOut => "尝试次数过多，请稍后再试",
            ErrorCode::RejectedByPeer => "对方拒绝了本次连接",
            ErrorCode::RelayOnly => "无法建立直连，已自动使用中继",
            ErrorCode::PunchFailed => "无法建立直连，已自动使用中继",
            ErrorCode::HandshakeFailed => "安全握手失败，请重试",
            ErrorCode::CryptoFailed => "会话密钥协商失败，请重试",
            ErrorCode::NetworkInterrupted => "网络已断开",
            ErrorCode::VersionIncompatible => "版本不兼容，请升级后重试",
            ErrorCode::PermissionMissing => "缺少系统权限，被控端需要授权屏幕录制",
            ErrorCode::CaptureFailed => "采集失败，可能是权限、显示器休眠或受保护内容",
            ErrorCode::EncoderUnavailable => "硬件编码不可用，已回退软件编码",
            ErrorCode::EntitlementDenied => "当前套餐不支持该画质",
            ErrorCode::Timeout => "操作超时，请重试",
            ErrorCode::Internal => "发生内部错误，请重试",
        }
    }

    /// 给用户可执行的下一步。
    pub fn next_step(&self) -> &'static str {
        match self {
            ErrorCode::InvalidConnectionCode => "检查连接码",
            ErrorCode::DeviceOffline => "唤醒并连接",
            ErrorCode::DeviceNotFound => "重新输入连接码",
            ErrorCode::WrongPassword => "重新输入密码",
            ErrorCode::LockedOut => "稍后重试或使用固定密码",
            ErrorCode::RejectedByPeer => "联系对方确认",
            ErrorCode::RelayOnly | ErrorCode::PunchFailed => "查看原因",
            ErrorCode::HandshakeFailed | ErrorCode::CryptoFailed => "重新连接",
            ErrorCode::NetworkInterrupted => "重新连接 / 网络诊断",
            ErrorCode::VersionIncompatible => "下载新版本",
            ErrorCode::PermissionMissing => "打开系统设置授权",
            ErrorCode::CaptureFailed => "重新检测 / 查看日志",
            ErrorCode::EncoderUnavailable => "继续使用软件编码",
            ErrorCode::EntitlementDenied => "查看套餐",
            ErrorCode::Timeout => "重试",
            ErrorCode::Internal => "重试 / 导出日志",
        }
    }
}

/// 统一错误类型：UI 只需要 `code` 就能给出原因和下一步。
#[derive(Debug, thiserror::Error)]
#[error("{code:?}: {detail}")]
pub struct LitedError {
    pub code: ErrorCode,
    pub detail: String,
}

impl LitedError {
    pub fn new(code: ErrorCode, detail: impl Into<String>) -> Self {
        Self { code, detail: detail.into() }
    }

    pub fn code(code: ErrorCode) -> Self {
        Self::new(code, code.user_message())
    }
}

impl From<serde_json::Error> for LitedError {
    fn from(e: serde_json::Error) -> Self {
        LitedError::new(ErrorCode::Internal, format!("json: {e}"))
    }
}

pub type Result<T> = std::result::Result<T, LitedError>;

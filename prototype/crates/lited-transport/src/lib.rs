//! # lited-transport
//!
//! 轻联 LiteLink 传输层：ICE 候选与选路、通道调度、链路统计。
//! 对应技术文档 §5（传输层设计）。
//!
//! ## 原型边界
//!
//! - 已实现：候选模型与优先级（RFC 8445 形式）、NAT 类型的连通性判定、
//!   按优先级的通道调度（保证输入/视频不被可靠流阻塞）、链路统计（RTT 抖动丢包）。
//! - 未实现：真实的 UDP socket 打洞、STUN 绑定请求、QUIC（quinn）握手与
//!   连接迁移。原型用确定性模型代替，接口与正式版一致。

pub mod channel;
pub mod ice;
pub mod stats;

pub use channel::{QueuedMessage, SendScheduler};
pub use ice::{
    candidates_for, perform_check, Candidate, CandidateKind, IceResult, NatType, NetworkProfile,
    PairCheck, PairState,
};
pub use stats::{LinkStats, StatsWindow};

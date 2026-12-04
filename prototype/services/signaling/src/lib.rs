//! # lited-signaling
//!
//! 轻联 LiteLink 原型信令服务库。
//!
//! 正式版中，信令服务只负责设备寻址与 SDP/ICE 交换，媒体走独立 QUIC 数据面；
//! 原型把"被控端会话"直接跑在信令进程内（见 [`demo::SessionFabric`]），
//! 以便在单机、无被控机、无屏幕录制权限的环境下端到端演示整条链路。
//!
//! 二进制入口 `signaling` 负责：托管前端 `web/`、提供 REST 接口、
//! 通过 WebSocket 把 [`lited_protocol::message::ServerEvent`] 实时推给控制端 UI。

pub mod demo;

pub use demo::{DemoDevice, SessionFabric};

//! # lited-media
//!
//! 轻联 LiteLink 媒体管线：采集、编码、静态检测。
//! 对应技术文档 §6（媒体管线）与 §6.3（码率阶梯）。
//!
//! ## 原型边界
//!
//! - 已实现：采集抽象（`FrameSource`）、编码抽象（`VideoEncoder`）、
//!   "静止桌面不发帧 / 后台 5fps"的静态检测、码率与质量参数映射。
//! - 原型替代：`SyntheticDesktop` 用软件光栅化的合成桌面代替
//!   DXGI Desktop Duplication / ScreenCaptureKit；编码用 JPEG 代替
//!   NVENC/QSV/AMF/VideoToolbox 硬编。接口与正式版一致，替换实现即可。
//! - 明确不做：零拷贝 GPU 表面、D3D11/Metal 渲染、H.264/HEVC/AV1。

pub mod encoder;
pub mod frame;
pub mod source;

pub use encoder::{EncodedFrame, JpegEncoder, StaticDetector, VideoEncoder};
pub use frame::Frame;
pub use source::{FrameSource, SyntheticDesktop, DEMO_MAX_HEIGHT, DEMO_MAX_WIDTH};

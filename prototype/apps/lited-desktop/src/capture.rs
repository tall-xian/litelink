//! 真实屏幕采集源（macOS / Windows）。
//!
//! 正式版会在各自平台用系统原生 API（macOS ScreenCaptureKit、Windows DXGI
//! Desktop Duplication）在 GPU 内完成采集与零拷贝（技术文档 §6.2）。本阶段用
//! 跨平台采集库 `xcap` 取得显示器 RGBA 位图，再缩放到当前画质档位的推流
//! 分辨率，作为与正式版接口一致的 [`FrameSource`] 注入会话织物。
//!
//! 这样"采集 → 编码 → ICE 选路 → 画质自适应"整条链路与信令服务里的合成桌面
//! 共用同一套实现，平台采集只是被替换的最后一环。

use std::sync::Arc;

use image::imageops::FilterType;
use image::RgbaImage;
use lited_core::fabric::SourceFactory;
use lited_media::{Frame, FrameSource};
use lited_protocol::error::{ErrorCode, LitedError, Result};
use lited_protocol::quality::QualityProfile;
use xcap::Monitor;

/// 显示器摘要（供工作台展示与后续多屏选择）。
#[derive(Debug, Clone, serde::Serialize)]
pub struct MonitorInfo {
    pub id: u32,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub is_primary: bool,
    pub scale_factor: f32,
}

/// 显示器句柄包装。
///
/// `xcap::Monitor` 在 Windows 上内部持有 `HMONITOR`（一个 Win32 显示器句柄），
/// 而 Win32 句柄会被 Rust 视为"非 Send/Sync 的裸指针"。但显示器句柄是进程级、
/// 无线程亲和性的稳定标识，xcap 的枚举与采集接口都不依赖调用线程，因此在
/// 会话线程间移动/共享是安全的。
///
/// SAFETY：我们只把句柄移动进会话线程并在该线程内串行使用，不违反任何 Win32
/// 线程亲和性约束；macOS 上 `Monitor` 本身已是 `Send + Sync`。这里显式声明，
/// 是为了让 [`SourceFactory`] 的 `Send + Sync` 约束在 Windows 上同样成立。
#[derive(Debug, Clone)]
pub struct MonitorHandle(pub Monitor);

unsafe impl Send for MonitorHandle {}
unsafe impl Sync for MonitorHandle {}

/// 枚举当前所有显示器。
pub fn list_monitors() -> Vec<Monitor> {
    Monitor::all().unwrap_or_default()
}

/// 选择主显示器；没有主显示器标记时退化为第一个。
pub fn pick_primary(monitors: &[Monitor]) -> Option<Monitor> {
    monitors
        .iter()
        .find(|m| m.is_primary().unwrap_or(false))
        .or_else(|| monitors.first())
        .cloned()
}

/// 生成显示器摘要。
pub fn describe(monitor: &Monitor) -> MonitorInfo {
    MonitorInfo {
        id: monitor.id().unwrap_or(0),
        name: monitor.friendly_name().unwrap_or_else(|_| "显示器".to_string()),
        width: monitor.width().unwrap_or(0),
        height: monitor.height().unwrap_or(0),
        is_primary: monitor.is_primary().unwrap_or(false),
        scale_factor: monitor.scale_factor().unwrap_or(1.0),
    }
}

/// 采集源工厂：按当前画质档位创建 [`ScreenCaptureSource`]。
///
/// 画质切换时 [`lited_core::fabric::SessionFabric`] 会重新调用本工厂，
/// 分辨率随之更新。
pub fn screen_factory(monitor: Monitor) -> SourceFactory {
    let handle = Arc::new(MonitorHandle(monitor));
    Box::new(move |profile: &QualityProfile, _at_ms: u64| -> Box<dyn FrameSource + Send> {
        Box::new(ScreenCaptureSource::new(handle.clone(), *profile))
    })
}

/// 基于 xcap 的屏幕采集源。
pub struct ScreenCaptureSource {
    monitor: Arc<MonitorHandle>,
    out_w: u32,
    out_h: u32,
}

impl ScreenCaptureSource {
    pub fn new(monitor: Arc<MonitorHandle>, profile: QualityProfile) -> Self {
        let (sw, sh) = source_size(&monitor.0);
        let (out_w, out_h) = fit_within(sw, sh, profile.width(), profile.height());
        Self { monitor, out_w, out_h }
    }
}

impl FrameSource for ScreenCaptureSource {
    fn resolution(&self) -> (u32, u32) {
        (self.out_w, self.out_h)
    }

    fn capture(&mut self, now_ms: u64) -> Result<Frame> {
        let image = self.monitor.0.capture_image().map_err(|e| {
            LitedError::new(ErrorCode::CaptureFailed, format!("屏幕采集失败：{e}"))
        })?;
        Ok(rgba_to_frame(&image, self.out_w, self.out_h, now_ms))
    }
}

/// 读取显示器物理分辨率（采集位图的原始尺寸）。
fn source_size(monitor: &Monitor) -> (u32, u32) {
    let w = monitor.width().unwrap_or(1920).max(1);
    let h = monitor.height().unwrap_or(1080).max(1);
    (w, h)
}

/// 在不超过档位上限的前提下，按源分辨率等比缩放；输出对齐到偶数边长，
/// 避免 JPEG 色度子采样出现边缘伪影。
pub fn fit_within(sw: u32, sh: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    if sw == 0 || sh == 0 {
        return (even(max_w), even(max_h));
    }
    let scale = (max_w as f32 / sw as f32)
        .min(max_h as f32 / sh as f32)
        .min(1.0);
    (even((sw as f32 * scale).round() as u32), even((sh as f32 * scale).round() as u32))
}

fn even(v: u32) -> u32 {
    (v.max(2)) & !1
}

/// RGBA 位图 → RGB 采集帧，必要时缩放到目标分辨率。
fn rgba_to_frame(image: &RgbaImage, out_w: u32, out_h: u32, now_ms: u64) -> Frame {
    let scaled;
    let src: &RgbaImage = if image.width() != out_w || image.height() != out_h {
        scaled = image::imageops::resize(image, out_w, out_h, FilterType::Triangle);
        &scaled
    } else {
        image
    };

    let mut rgb = Vec::with_capacity((out_w as usize) * (out_h as usize) * 3);
    for px in src.pixels() {
        let p = px.0;
        rgb.push(p[0]);
        rgb.push(p[1]);
        rgb.push(p[2]);
    }
    Frame::new(out_w, out_h, rgb, now_ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_within_keeps_aspect_ratio_and_caps() {
        // 1080p 源 → 720P 档位：等比缩放到 720P
        assert_eq!(fit_within(1920, 1080, 1280, 720), (1280, 720));
        // 超宽屏源 → 标准 1080P 档位：以宽度受限，高度不足
        assert_eq!(fit_within(3440, 1440, 1920, 1080), (1920, 804));
        // 源分辨率低于档位上限：不放大
        assert_eq!(fit_within(1280, 720, 2560, 1440), (1280, 720));
    }

    #[test]
    fn even_alignment() {
        assert_eq!(even(1), 2);
        assert_eq!(even(3), 2);
        assert_eq!(even(101), 100);
    }

    #[test]
    fn rgba_conversion_drops_alpha_and_resizes() {
        let img = RgbaImage::from_raw(4, 2, vec![10u8; 4 * 2 * 4]).unwrap();
        let frame = rgba_to_frame(&img, 2, 1, 123);
        assert_eq!(frame.width, 2);
        assert_eq!(frame.height, 1);
        assert_eq!(frame.byte_len(), 2 * 1 * 3);
        assert_eq!(frame.rgb, vec![10u8; 6]);
        assert_eq!(frame.captured_at_ms, 123);
    }
}

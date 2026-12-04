//! 视频编码抽象与静止检测。
//!
//! 正式版：Windows 走 NVENC/QSV/AMF，macOS 走 VideoToolbox，Linux 走 VA-API，
//! 尽量在 GPU 内完成 D3D11/Metal 纹理 → 码流（技术文档 §6.3/§6.4）。
//! 原型用软件 JPEG 代替硬编，接口与正式版一致（`VideoEncoder`），
//! 替换实现即可，不改变上层（会话管线、传输层）的任何调用方式。

use lited_protocol::quality::QualityProfile;

use crate::frame::Frame;

/// 编码后的帧。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncodedFrame {
    /// 序号，从 1 开始，用于丢帧与乱序重组。
    pub seq: u64,
    /// 是否是关键帧（JPEG 每帧都是关键帧，H.264 里用于请求 IDR）。
    pub keyframe: bool,
    /// 编码后的字节。
    pub data: Vec<u8>,
    /// 编码耗时（毫秒），用于判断是否超出帧预算。
    pub encode_ms: u64,
    /// 该帧对应的采集时间戳。
    pub captured_at_ms: u64,
    pub width: u32,
    pub height: u32,
}

impl EncodedFrame {
    pub fn byte_len(&self) -> usize {
        self.data.len()
    }
}

/// 编码器抽象。正式版的四个平台实现都实现该 trait。
pub trait VideoEncoder {
    /// 编码一帧；返回 `None` 表示该帧被跳过（例如编码器内部丢弃）。
    fn encode(&mut self, frame: &Frame, seq: u64) -> Option<EncodedFrame>;
    /// 当前生效的画质档位。
    fn profile(&self) -> QualityProfile;
    /// 运行时切换画质档位（自适应降/升档调用）。
    fn set_profile(&mut self, profile: QualityProfile);
    /// 最近一帧的 JPEG 质量（仅原型档位相关，正式版走码率控制）。
    fn quality(&self) -> u8;
}

/// 原型 JPEG 编码器。
///
/// 用质量参数近似码率阶梯（技术文档 §6.3）：
/// 省流 40 / 流畅 60 / 标准 75 / 高清 85 / 超清 90。
#[derive(Debug, Clone)]
pub struct JpegEncoder {
    profile: QualityProfile,
}

impl JpegEncoder {
    pub fn new(profile: QualityProfile) -> Self {
        Self { profile }
    }

    /// 画质档位 → JPEG 质量映射。
    pub fn quality_for(profile: QualityProfile) -> u8 {
        match profile {
            QualityProfile::DataSaver => 40,
            QualityProfile::Smooth => 60,
            QualityProfile::Standard => 75,
            QualityProfile::High => 85,
            QualityProfile::Ultra => 90,
        }
    }
}

impl VideoEncoder for JpegEncoder {
    fn encode(&mut self, frame: &Frame, seq: u64) -> Option<EncodedFrame> {
        let started = now_ms();
        let quality = Self::quality_for(self.profile);

        // 组装 RGB 缓冲交给编码后端。
        let buf = image::RgbImage::from_raw(frame.width, frame.height, frame.rgb.clone())?;
        let mut out = Vec::new();
        let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality);
        enc.encode_image(&buf).ok()?;

        Some(EncodedFrame {
            seq,
            keyframe: true,
            data: out,
            encode_ms: now_ms().saturating_sub(started),
            captured_at_ms: frame.captured_at_ms,
            width: frame.width,
            height: frame.height,
        })
    }

    fn profile(&self) -> QualityProfile {
        self.profile
    }

    fn set_profile(&mut self, profile: QualityProfile) {
        self.profile = profile;
    }

    fn quality(&self) -> u8 {
        Self::quality_for(self.profile)
    }
}

/// 静止桌面检测（技术文档 §6.5）：
/// 画面无变化时不发帧；连续静止超过阈值降到后台 5fps，避免空跑占带宽。
#[derive(Debug, Clone)]
pub struct StaticDetector {
    last_fingerprint: Option<u64>,
    /// 连续未变化帧数。
    unchanged_frames: u32,
    /// 进入"静止"状态后允许的保活帧间隔（毫秒），默认 200ms ≈ 5fps。
    keepalive_ms: u64,
    /// 达到该未变化帧数后判定为静止。
    still_threshold: u32,
    last_kept_alive_ms: u64,
}

/// 一次采集的编码决策。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureDecision {
    /// 画面有变化，正常发帧。
    Changed,
    /// 刚进入静止状态，发最后一帧让对端也停住。
    EnteredStill,
    /// 仍在静止中，按保活间隔发一帧心跳。
    KeepAlive,
    /// 静止中，本帧跳过不发。
    Skipped,
}

impl Default for StaticDetector {
    fn default() -> Self {
        Self::new()
    }
}

impl StaticDetector {
    pub fn new() -> Self {
        Self {
            last_fingerprint: None,
            unchanged_frames: 0,
            keepalive_ms: 200,
            still_threshold: 3,
            last_kept_alive_ms: 0,
        }
    }

    pub fn with_parameters(still_threshold: u32, keepalive_ms: u64) -> Self {
        Self {
            still_threshold: still_threshold.max(1),
            keepalive_ms,
            ..Self::new()
        }
    }

    /// 当前是否处于静止状态。
    pub fn is_still(&self) -> bool {
        self.unchanged_frames >= self.still_threshold
    }

    /// 连续未变化帧数。
    pub fn unchanged_frames(&self) -> u32 {
        self.unchanged_frames
    }

    /// 依据帧指纹与时间戳决定本帧如何处理。
    pub fn decide(&mut self, frame: &Frame) -> CaptureDecision {
        let fp = frame.fingerprint();
        let changed = self.last_fingerprint != Some(fp);
        self.last_fingerprint = Some(fp);

        if changed {
            let was_still = self.is_still();
            self.unchanged_frames = 0;
            self.last_kept_alive_ms = frame.captured_at_ms;
            return if was_still { CaptureDecision::EnteredStill } else { CaptureDecision::Changed };
        }

        // 未变化
        self.unchanged_frames = self.unchanged_frames.saturating_add(1);
        if self.unchanged_frames == self.still_threshold {
            self.last_kept_alive_ms = frame.captured_at_ms;
            return CaptureDecision::EnteredStill;
        }
        if self.is_still() {
            if frame.captured_at_ms.saturating_sub(self.last_kept_alive_ms) >= self.keepalive_ms {
                self.last_kept_alive_ms = frame.captured_at_ms;
                return CaptureDecision::KeepAlive;
            }
            return CaptureDecision::Skipped;
        }
        CaptureDecision::Changed
    }
}

fn now_ms() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(w: u32, h: u32, v: u8, ts: u64) -> Frame {
        Frame::new(w, h, vec![v; (w * h * 3) as usize], ts)
    }

    #[test]
    fn jpeg_encoder_produces_decodable_output() {
        let mut enc = JpegEncoder::new(QualityProfile::Standard);
        let frame = solid(64, 48, 128, 0);
        let out = enc.encode(&frame, 1).unwrap();
        assert_eq!(out.seq, 1);
        assert!(out.keyframe);
        assert!(out.byte_len() > 0);
        // JPEG 魔数 SOI = FF D8
        assert_eq!(&out.data[..2], &[0xFF, 0xD8]);
        // 能解码回原始尺寸
        let decoded = image::load_from_memory(&out.data).unwrap();
        assert_eq!(decoded.width(), 64);
        assert_eq!(decoded.height(), 48);
    }

    #[test]
    fn quality_follows_profile() {
        let mut enc = JpegEncoder::new(QualityProfile::DataSaver);
        assert_eq!(enc.quality(), 40);
        enc.set_profile(QualityProfile::Ultra);
        assert_eq!(enc.quality(), 90);
        assert_eq!(enc.profile(), QualityProfile::Ultra);
    }

    #[test]
    fn higher_quality_yields_larger_or_equal_payload_on_noisy_frame() {
        let mut data = vec![0u8; 96 * 96 * 3];
        for (i, b) in data.iter_mut().enumerate() {
            *b = (i.wrapping_mul(37) % 256) as u8;
        }
        let frame = Frame::new(96, 96, data, 0);

        let mut lo = JpegEncoder::new(QualityProfile::DataSaver);
        let mut hi = JpegEncoder::new(QualityProfile::Ultra);
        let lo_out = lo.encode(&frame, 1).unwrap();
        let hi_out = hi.encode(&frame, 1).unwrap();
        assert!(
            hi_out.byte_len() >= lo_out.byte_len(),
            "高质量不应小于低质量：{} vs {}",
            hi_out.byte_len(),
            lo_out.byte_len()
        );
    }

    #[test]
    fn detector_marks_change_then_still() {
        let mut d = StaticDetector::with_parameters(3, 200);
        assert_eq!(d.decide(&solid(32, 32, 10, 0)), CaptureDecision::Changed);
        // 同一画面连续不变
        assert_eq!(d.decide(&solid(32, 32, 10, 16)), CaptureDecision::Changed);
        assert_eq!(d.decide(&solid(32, 32, 10, 32)), CaptureDecision::Changed);
        // 第 3 次未变化 → 进入静止
        assert_eq!(d.decide(&solid(32, 32, 10, 48)), CaptureDecision::EnteredStill);
        assert!(d.is_still());
    }

    #[test]
    fn detector_skips_until_keepalive_interval() {
        let mut d = StaticDetector::with_parameters(1, 200);
        d.decide(&solid(32, 32, 5, 0)); // Changed（首帧）
        d.decide(&solid(32, 32, 5, 10)); // 未变化 → EnteredStill
        // 100ms 后仍在静止窗口内 → 跳过
        assert_eq!(d.decide(&solid(32, 32, 5, 110)), CaptureDecision::Skipped);
        // 超过 200ms 保活间隔 → 心跳帧
        assert_eq!(d.decide(&solid(32, 32, 5, 320)), CaptureDecision::KeepAlive);
    }

    #[test]
    fn detector_resumes_on_change() {
        let mut d = StaticDetector::with_parameters(1, 200);
        d.decide(&solid(32, 32, 5, 0));
        d.decide(&solid(32, 32, 5, 10)); // still
        assert_eq!(d.decide(&solid(32, 32, 200, 20)), CaptureDecision::EnteredStill);
        assert_eq!(d.unchanged_frames(), 0);
        assert!(!d.is_still());
    }
}

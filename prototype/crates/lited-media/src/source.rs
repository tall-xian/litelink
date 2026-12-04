//! 采集抽象与合成桌面采集源。
//!
//! 正式版：Windows 用 DXGI Desktop Duplication、macOS 用 ScreenCaptureKit、
//! Linux 用 PipeWire/X11（技术文档 §6.2）。原型用软件光栅化的合成桌面，
//! 保证在没有被控机、没有屏幕录制权限的机器上也能端到端演示整条管线。

use lited_protocol::error::{ErrorCode, LitedError, Result};
use lited_protocol::quality::QualityProfile;

use crate::frame::Frame;

/// 原型推流分辨率上限：软件 JPEG 编码的吞吐上限，正式版由 GPU 硬编解决。
pub const DEMO_MAX_WIDTH: u32 = 1280;
pub const DEMO_MAX_HEIGHT: u32 = 720;

/// 采集源抽象。正式版的三种平台实现都实现该 trait。
pub trait FrameSource {
    /// 当前采集分辨率。
    fn resolution(&self) -> (u32, u32);
    /// 采集一帧。
    fn capture(&mut self, now_ms: u64) -> Result<Frame>;
}

/// 合成桌面：模拟一台正在写代码的开发机桌面。
#[derive(Debug, Clone)]
pub struct SyntheticDesktop {
    width: u32,
    height: u32,
    started_ms: u64,
    /// 是否随时间变化；关闭后同一时刻渲染结果稳定（用于测试静止判定）。
    animate: bool,
    frames: u64,
    /// 模拟采集偶发失败（技术文档 §6.2 异常：采集失败/黑屏）
    fail_after: Option<u64>,
}

impl SyntheticDesktop {
    pub fn new(width: u32, height: u32, started_ms: u64) -> Self {
        Self {
            width: width.max(320),
            height: height.max(240),
            started_ms,
            animate: true,
            frames: 0,
            fail_after: None,
        }
    }

    /// 按画质档位构建，并受原型推流上限约束。
    pub fn for_profile(profile: QualityProfile, started_ms: u64) -> Self {
        let width = profile.width().min(DEMO_MAX_WIDTH);
        let height = profile.height().min(DEMO_MAX_HEIGHT);
        Self::new(width, height, started_ms)
    }

    /// 静止版本（用于测试"画面无变化不发帧"）。
    pub fn still(width: u32, height: u32, started_ms: u64) -> Self {
        let mut s = Self::new(width, height, started_ms);
        s.animate = false;
        s
    }

    pub fn frames_captured(&self) -> u64 {
        self.frames
    }

    /// 渲染一帧合成桌面。
    pub fn render(&self, now_ms: u64) -> Frame {
        let t = if self.animate {
            (now_ms.saturating_sub(self.started_ms)) as f32 / 1000.0
        } else {
            0.0
        };
        let mut canvas = Canvas::new(self.width, self.height);
        self.paint(&mut canvas, t);
        Frame::new(self.width, self.height, canvas.into_bytes(), now_ms)
    }

    fn paint(&self, c: &mut Canvas, t: f32) {
        let (w, h) = (self.width as f32, self.height as f32);

        // 1. 背景竖向渐变
        for y in 0..self.height as i32 {
            let k = y as f32 / h;
            let col = [
                lerp(12.0, 24.0, k) as u8,
                lerp(18.0, 34.0, k) as u8,
                lerp(28.0, 48.0, k) as u8,
            ];
            c.fill_rect(0, y, self.width as i32, 1, col);
        }

        // 2. 主窗口
        let win_x = (w * 0.06) as i32;
        let win_y = (h * 0.09) as i32;
        let win_w = (w * 0.64) as i32;
        let win_h = (h * 0.72) as i32;
        c.fill_rect(win_x, win_y, win_w, win_h, [30, 40, 54]);
        c.stroke_rect(win_x, win_y, win_w, win_h, [46, 58, 76]);

        // 2.1 标题栏与窗口按钮
        let bar_h = ((h * 0.045) as i32).max(18);
        c.fill_rect(win_x + 1, win_y + 1, win_w - 2, bar_h, [40, 52, 70]);
        for (i, col) in [[240, 68, 56], [247, 144, 9], [18, 183, 106]].iter().enumerate() {
            let cx = win_x + 16 + i as i32 * 20;
            c.disc(cx, win_y + bar_h / 2, 5, *col);
        }

        // 3. 编辑器左栏（文件树）
        let side_w = (win_w as f32 * 0.24) as i32;
        let body_y = win_y + bar_h + 1;
        let body_h = win_h - bar_h - 2;
        c.fill_rect(win_x + 1, body_y, side_w, body_h, [26, 34, 46]);
        for row in 0..10 {
            let y = body_y + 14 + row * 22;
            if y + 12 > body_y + body_h {
                break;
            }
            let seed = pseudo_rand(row as u32 * 7 + 3);
            let indent = if row % 3 == 0 { 0 } else { 14 };
            let rw = 46 + (seed % 60) as i32;
            let col = if row % 4 == 0 { [86, 140, 255] } else { [110, 125, 145] };
            c.fill_rect(win_x + 12 + indent, y, rw.min(side_w - 24 - indent), 7, col);
        }

        // 4. 代码行（带"语法高亮"）
        let code_x = win_x + side_w + 18;
        let code_w = win_w - side_w - 34;
        let line_h = 18;
        let max_lines = ((body_h - 24) / line_h).max(1);
        for line in 0..max_lines.min(26) {
            let y = body_y + 16 + line * line_h;
            let seed = pseudo_rand(line as u32);
            let segments = 2 + (seed % 3) as i32;
            let mut x = code_x;
            let mut seg = 0;
            while seg < segments && x < code_x + code_w - 8 {
                let width = 40 + (pseudo_rand(line as u32 * 31 + seg as u32) % 130) as i32;
                let width = width.min(code_x + code_w - x);
                let col = match (line + seg) % 4 {
                    0 => [86, 140, 255],
                    1 => [247, 144, 9],
                    2 => [18, 183, 106],
                    _ => [200, 215, 235],
                };
                c.fill_rect(x, y, width, 8, col);
                x += width + 12;
                seg += 1;
            }
            // 注释行用更暗的颜色
            if line % 7 == 5 {
                c.fill_rect(code_x, y, (code_w as f32 * 0.42) as i32, 8, [90, 105, 125]);
            }
        }

        // 5. 光标（输入闪烁）
        let caret_line = ((t * 2.0) as i32) % max_lines.min(26).max(1);
        let caret_y = body_y + 16 + caret_line * line_h;
        let caret_x = code_x + 180 + ((t * 90.0) as i32 % 220);
        c.fill_rect(caret_x, caret_y - 1, 3, 12, [91, 140, 255]);

        // 6. 扫描高亮（让画面明显在变化）
        let sweep_x = ((t * 140.0) as i32) % self.width as i32;
        c.blend_rect(sweep_x - 18, 0, 36, self.height as i32, [91, 140, 255], 0.10);

        // 7. 窗口内进度条
        let bar_y = win_y + win_h - 26;
        let bar_full = (win_w as f32 * 0.5) as i32;
        c.fill_rect(code_x, bar_y, bar_full, 6, [36, 46, 62]);
        let progress = ((t % 6.0) / 6.0 * bar_full as f32) as i32;
        c.fill_rect(code_x, bar_y, progress, 6, [47, 107, 255]);

        // 8. 任务栏
        let task_h = ((h * 0.065) as i32).max(20);
        c.fill_rect(0, self.height as i32 - task_h, self.width as i32, task_h, [16, 22, 32]);
        for (i, col) in [[47, 107, 255], [247, 144, 9], [18, 183, 106], [110, 125, 145]]
            .iter()
            .enumerate()
        {
            c.round_rect(18 + i as i32 * 34, self.height as i32 - task_h + 8, 24, 20, 5, *col);
        }

        // 9. 右上角时钟 mm:ss（5x7 位图字体，3 倍缩放）
        let total = t as u32;
        let text = format!("{:02}:{:02}", (total / 60) % 100, total % 60);
        let scale = 3;
        let text_w = text.len() as i32 * 6 * scale;
        c.draw_text(
            &text,
            self.width as i32 - text_w - 24,
            20,
            scale,
            [232, 237, 245],
        );

        // 10. 鼠标指针
        let mx = (w * 0.34 + 90.0 * (t * 0.7).sin()) as i32;
        let my = (h * 0.52 + 60.0 * (t * 0.9).cos()) as i32;
        c.arrow_cursor(mx, my, [248, 250, 252]);
    }
}

impl FrameSource for SyntheticDesktop {
    fn resolution(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    fn capture(&mut self, now_ms: u64) -> Result<Frame> {
        self.frames += 1;
        if let Some(limit) = self.fail_after {
            if self.frames > limit {
                return Err(LitedError::new(ErrorCode::CaptureFailed, "合成采集源已停止"));
            }
        }
        Ok(self.render(now_ms))
    }
}

fn lerp(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}

/// 确定性伪随机，保证同一行在同一帧与不同帧之间颜色宽度稳定（否则静止判定会失效）。
fn pseudo_rand(seed: u32) -> u32 {
    let mut x = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
    x ^= x >> 13;
    x = x.wrapping_mul(1_654_522_989);
    (x >> 8) & 0x00FF_FFFF
}

/// 5x7 位图字体：0-9 与冒号。
const FONT5X7: [[u8; 7]; 11] = [
    [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110], // 0
    [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110], // 1
    [0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b01000, 0b11111], // 2
    [0b11111, 0b00010, 0b00100, 0b00010, 0b00001, 0b10001, 0b01110], // 3
    [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010], // 4
    [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110], // 5
    [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110], // 6
    [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000], // 7
    [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110], // 8
    [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100], // 9
    [0b00000, 0b00100, 0b00100, 0b00000, 0b00100, 0b00100, 0b00000], // :
];

struct Canvas {
    width: u32,
    height: u32,
    buf: Vec<u8>,
}

impl Canvas {
    fn new(width: u32, height: u32) -> Self {
        Self { width, height, buf: vec![0u8; (width * height * 3) as usize] }
    }

    fn into_bytes(self) -> Vec<u8> {
        self.buf
    }

    fn put(&mut self, x: i32, y: i32, c: [u8; 3]) {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return;
        }
        let idx = ((y as u32 * self.width + x as u32) * 3) as usize;
        self.buf[idx] = c[0];
        self.buf[idx + 1] = c[1];
        self.buf[idx + 2] = c[2];
    }

    fn blend(&mut self, x: i32, y: i32, c: [u8; 3], alpha: f32) {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return;
        }
        let a = alpha.clamp(0.0, 1.0);
        let idx = ((y as u32 * self.width + x as u32) * 3) as usize;
        for i in 0..3 {
            let dst = self.buf[idx + i] as f32;
            self.buf[idx + i] = (dst * (1.0 - a) + c[i] as f32 * a).round() as u8;
        }
    }

    fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: [u8; 3]) {
        for yy in y..y + h {
            for xx in x..x + w {
                self.put(xx, yy, c);
            }
        }
    }

    fn blend_rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: [u8; 3], alpha: f32) {
        for yy in y..y + h {
            for xx in x..x + w {
                self.blend(xx, yy, c, alpha);
            }
        }
    }

    fn stroke_rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: [u8; 3]) {
        self.fill_rect(x, y, w, 1, c);
        self.fill_rect(x, y + h - 1, w, 1, c);
        self.fill_rect(x, y, 1, h, c);
        self.fill_rect(x + w - 1, y, 1, h, c);
    }

    fn round_rect(&mut self, x: i32, y: i32, w: i32, h: i32, r: i32, c: [u8; 3]) {
        for yy in 0..h {
            for xx in 0..w {
                let dx = if xx < r {
                    r - xx
                } else if xx >= w - r {
                    xx - (w - r - 1)
                } else {
                    0
                };
                let dy = if yy < r {
                    r - yy
                } else if yy >= h - r {
                    yy - (h - r - 1)
                } else {
                    0
                };
                if dx * dx + dy * dy <= r * r {
                    self.put(x + xx, y + yy, c);
                }
            }
        }
    }

    fn disc(&mut self, cx: i32, cy: i32, r: i32, c: [u8; 3]) {
        for yy in -r..=r {
            for xx in -r..=r {
                if xx * xx + yy * yy <= r * r {
                    self.put(cx + xx, cy + yy, c);
                }
            }
        }
    }

    /// 鼠标指针（简化的箭头形状）。
    fn arrow_cursor(&mut self, x: i32, y: i32, c: [u8; 3]) {
        for row in 0..16 {
            let width = (row / 2 + 1).min(6);
            self.fill_rect(x, y + row, width, 1, c);
        }
        for row in 4..12 {
            self.fill_rect(x + 6, y + row, 4, 1, c);
        }
    }

    fn draw_text(&mut self, text: &str, x: i32, y: i32, scale: i32, c: [u8; 3]) {
        let mut cursor = x;
        for ch in text.chars() {
            let glyph = match ch {
                '0'..='9' => (ch as u8 - b'0') as usize,
                ':' => 10,
                _ => {
                    cursor += 6 * scale;
                    continue;
                }
            };
            for (row, bits) in FONT5X7[glyph].iter().enumerate() {
                for col in 0..5 {
                    if bits & (1 << (4 - col)) != 0 {
                        self.fill_rect(
                            cursor + col * scale,
                            y + row as i32 * scale,
                            scale,
                            scale,
                            c,
                        );
                    }
                }
            }
            cursor += 6 * scale;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolution_follows_profile_but_is_capped() {
        let saver = SyntheticDesktop::for_profile(QualityProfile::DataSaver, 0);
        assert_eq!(saver.resolution(), (960, 540));

        let ultra = SyntheticDesktop::for_profile(QualityProfile::Ultra, 0);
        assert_eq!(ultra.resolution(), (DEMO_MAX_WIDTH, DEMO_MAX_HEIGHT));
    }

    #[test]
    fn renders_expected_buffer_size() {
        let mut src = SyntheticDesktop::for_profile(QualityProfile::Smooth, 0);
        let frame = src.capture(0).unwrap();
        assert_eq!(frame.width, 1280);
        assert_eq!(frame.height, 720);
        assert_eq!(frame.byte_len(), 1280 * 720 * 3);
    }

    #[test]
    fn animated_frames_differ_over_time() {
        let mut src = SyntheticDesktop::new(320, 240, 0);
        let a = src.capture(0).unwrap();
        let b = src.capture(2_000).unwrap();
        assert_ne!(a.fingerprint(), b.fingerprint());
    }

    #[test]
    fn still_source_produces_identical_fingerprints() {
        let mut src = SyntheticDesktop::still(320, 240, 0);
        let a = src.capture(0).unwrap();
        let b = src.capture(5_000).unwrap();
        assert_eq!(a.fingerprint(), b.fingerprint());
    }

    #[test]
    fn capture_counter_advances() {
        let mut src = SyntheticDesktop::new(320, 240, 0);
        assert_eq!(src.frames_captured(), 0);
        src.capture(0).unwrap();
        src.capture(16).unwrap();
        assert_eq!(src.frames_captured(), 2);
    }

    #[test]
    fn font_glyphs_are_five_bits_wide() {
        for glyph in FONT5X7.iter() {
            for row in glyph.iter() {
                assert!(*row <= 0b11111, "字形超出 5 位");
            }
        }
    }
}

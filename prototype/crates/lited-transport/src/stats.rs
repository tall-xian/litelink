//! 链路与媒体统计。
//!
//! 技术文档 §10.1：连接成功率、首帧、RTT、丢包、抖动、帧率、码率、流量。
//! UI 顶部的链路徽章与"会话信息"面板直接消费这些数据。

use std::collections::VecDeque;

/// 滚动窗口，用于延迟曲线（产品文档 §6.5 的 `▁▂▂▁▂▃▂▁▂▁`）。
#[derive(Debug, Clone)]
pub struct StatsWindow {
    samples: VecDeque<f32>,
    capacity: usize,
}

impl StatsWindow {
    pub fn new(capacity: usize) -> Self {
        Self { samples: VecDeque::with_capacity(capacity), capacity: capacity.max(1) }
    }

    pub fn push(&mut self, value: f32) {
        if self.samples.len() == self.capacity {
            self.samples.pop_front();
        }
        self.samples.push_back(value);
    }

    pub fn values(&self) -> Vec<f32> {
        self.samples.iter().copied().collect()
    }

    pub fn len(&self) -> usize {
        self.samples.len()
    }

    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }

    pub fn average(&self) -> f32 {
        if self.samples.is_empty() {
            return 0.0;
        }
        self.samples.iter().sum::<f32>() / self.samples.len() as f32
    }

    pub fn max(&self) -> f32 {
        self.samples.iter().copied().fold(f32::MIN, f32::max)
    }

    pub fn min(&self) -> f32 {
        self.samples.iter().copied().fold(f32::MAX, f32::min)
    }

    /// 归一化后转成区块字符，用于命令行与日志。
    pub fn sparkline(&self) -> String {
        const BLOCKS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
        if self.samples.is_empty() {
            return String::new();
        }
        let min = self.min();
        let max = self.max();
        let span = (max - min).max(f32::EPSILON);
        self.samples
            .iter()
            .map(|v| {
                let norm = ((v - min) / span).clamp(0.0, 1.0);
                BLOCKS[(norm * (BLOCKS.len() - 1) as f32).round() as usize]
            })
            .collect()
    }
}

/// 会话链路统计。
#[derive(Debug, Clone)]
pub struct LinkStats {
    rtt_ms: f32,
    jitter_ms: f32,
    /// 指数加权系数
    alpha: f32,
    sent_frames: u64,
    dropped_frames: u64,
    sent_bytes: u64,
    encoded_ms: f32,
    decoded_ms: f32,
    rtt_window: StatsWindow,
}

impl Default for LinkStats {
    fn default() -> Self {
        Self::new(0.2, 60)
    }
}

impl LinkStats {
    pub fn new(alpha: f32, window: usize) -> Self {
        Self {
            rtt_ms: 0.0,
            jitter_ms: 0.0,
            alpha: alpha.clamp(0.01, 1.0),
            sent_frames: 0,
            dropped_frames: 0,
            sent_bytes: 0,
            encoded_ms: 0.0,
            decoded_ms: 0.0,
            rtt_window: StatsWindow::new(window),
        }
    }

    /// 记录一个 RTT 采样（EWMA + 抖动）。
    pub fn record_rtt(&mut self, rtt_ms: f32) {
        if self.rtt_ms == 0.0 {
            self.rtt_ms = rtt_ms;
        } else {
            let delta = (rtt_ms - self.rtt_ms).abs();
            self.jitter_ms = self.jitter_ms * (1.0 - self.alpha) + delta * self.alpha;
            self.rtt_ms = self.rtt_ms * (1.0 - self.alpha) + rtt_ms * self.alpha;
        }
        self.rtt_window.push(rtt_ms);
    }

    pub fn record_frame_sent(&mut self, bytes: usize, encode_ms: f32) {
        self.sent_frames += 1;
        self.sent_bytes += bytes as u64;
        self.encoded_ms = self.encoded_ms * 0.8 + encode_ms * 0.2;
    }

    pub fn record_frame_dropped(&mut self) {
        self.dropped_frames += 1;
    }

    pub fn record_frame_received(&mut self, decode_ms: f32) {
        self.decoded_ms = self.decoded_ms * 0.8 + decode_ms * 0.2;
    }

    pub fn rtt_ms(&self) -> f32 {
        self.rtt_ms
    }

    pub fn jitter_ms(&self) -> f32 {
        self.jitter_ms
    }

    pub fn sent_frames(&self) -> u64 {
        self.sent_frames
    }

    pub fn dropped_frames(&self) -> u64 {
        self.dropped_frames
    }

    pub fn sent_bytes(&self) -> u64 {
        self.sent_bytes
    }

    /// 丢帧率（0.0–1.0）。
    pub fn loss_ratio(&self) -> f32 {
        let total = self.sent_frames + self.dropped_frames;
        if total == 0 {
            0.0
        } else {
            self.dropped_frames as f32 / total as f32
        }
    }

    pub fn encode_ms(&self) -> f32 {
        self.encoded_ms
    }

    pub fn decode_ms(&self) -> f32 {
        self.decoded_ms
    }

    pub fn rtt_window(&self) -> &StatsWindow {
        &self.rtt_window
    }

    /// 由最近窗口估算瞬时带宽（Mbps），`elapsed_ms` 为窗口时长。
    pub fn mbps(&self, elapsed_ms: u64) -> f32 {
        if elapsed_ms == 0 {
            return 0.0;
        }
        (self.sent_bytes as f64 * 8.0 / (elapsed_ms as f64 / 1000.0) / 1_000_000.0) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ewma_smooths_rtt() {
        let mut stats = LinkStats::new(0.5, 10);
        stats.record_rtt(20.0);
        assert!((stats.rtt_ms() - 20.0).abs() < f32::EPSILON);
        stats.record_rtt(40.0);
        // 20*0.5 + 40*0.5 = 30
        assert!((stats.rtt_ms() - 30.0).abs() < 0.001);
    }

    #[test]
    fn jitter_tracks_absolute_deviation() {
        let mut stats = LinkStats::new(0.5, 10);
        stats.record_rtt(20.0);
        stats.record_rtt(60.0);
        assert!(stats.jitter_ms() > 0.0);
        assert!(stats.jitter_ms() <= 40.0);
    }

    #[test]
    fn loss_ratio_counts_dropped_frames() {
        let mut stats = LinkStats::default();
        for _ in 0..9 {
            stats.record_frame_sent(1000, 3.0);
        }
        stats.record_frame_dropped();
        assert!((stats.loss_ratio() - 0.1).abs() < 0.001);
    }

    #[test]
    fn mbps_is_computed_from_bytes_and_time() {
        let mut stats = LinkStats::default();
        stats.record_frame_sent(125_000, 5.0); // 1 Mbit
        let mbps = stats.mbps(1000);
        assert!((mbps - 1.0).abs() < 0.01, "got {mbps}");
    }

    #[test]
    fn sparkline_has_one_char_per_sample() {
        let mut w = StatsWindow::new(10);
        for v in [10.0, 30.0, 20.0, 50.0] {
            w.push(v);
        }
        assert_eq!(w.sparkline().chars().count(), 4);
        assert_eq!(w.average(), 27.5);
    }

    #[test]
    fn window_evicts_oldest_beyond_capacity() {
        let mut w = StatsWindow::new(3);
        for v in [1.0, 2.0, 3.0, 4.0] {
            w.push(v);
        }
        assert_eq!(w.values(), vec![2.0, 3.0, 4.0]);
    }
}

//! 画质自适应：带滞回的降级/恢复策略。
//!
//! 依据技术文档 §6.5：
//! 1. 网络波动时**先降帧率（30→20）保住清晰度**；
//! 2. 仍不足再**下调分辨率**（1080P→720P→540P）；
//! 3. 最后**下调码率与压缩质量**；
//! 4. 恢复时逐级回升，且**升档比降档更保守**（更长观察窗口 + 冷却），
//!    避免在阈值附近反复横跳造成"画质震荡"。
//!
//! 本模块是纯逻辑、无 IO：输入是网络采样，输出是一次升降档决策，
//! 因此可以被完整单测覆盖。

use lited_protocol::quality::{Plan, QualityLadder, QualityMode, QualityProfile};
use serde::{Deserialize, Serialize};

/// 一次网络采样。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NetworkSample {
    pub ts_ms: u64,
    pub rtt_ms: f32,
    pub jitter_ms: f32,
    /// 0.0–1.0
    pub loss_ratio: f32,
}

impl NetworkSample {
    pub fn new(ts_ms: u64, rtt_ms: f32, jitter_ms: f32, loss_ratio: f32) -> Self {
        Self { ts_ms, rtt_ms, jitter_ms, loss_ratio }
    }
}

/// 触发升降档的阈值与滞回参数。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AdaptiveThresholds {
    /// 超过任一"差"阈值即计为一次差采样。
    pub bad_rtt_ms: f32,
    pub bad_jitter_ms: f32,
    pub bad_loss_ratio: f32,
    /// 同时满足"好"阈值才计为一次好采样。
    pub good_rtt_ms: f32,
    pub good_loss_ratio: f32,
    /// 连续多少次差采样才降档。
    pub bad_samples: u32,
    /// 连续多少次好采样才升档（比降档更保守，制造滞回）。
    pub good_samples: u32,
    /// 两次画质变更之间的最小间隔，防止抖动。
    pub cooldown_ms: u64,
}

impl Default for AdaptiveThresholds {
    fn default() -> Self {
        Self {
            bad_rtt_ms: 200.0,
            bad_jitter_ms: 60.0,
            bad_loss_ratio: 0.05,
            good_rtt_ms: 90.0,
            good_loss_ratio: 0.01,
            bad_samples: 5,
            good_samples: 20,
            cooldown_ms: 4_000,
        }
    }
}

/// 实际生效的画质参数（由档位 + 帧率裁剪 + 码率地板推导）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct EffectiveQuality {
    pub profile: QualityProfile,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub target_kbps: u32,
}

/// 一次自适应决策。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdaptiveAction {
    /// 维持当前画质。
    Hold,
    /// 降档。
    StepDown { to: EffectiveQuality, reason: String },
    /// 升档。
    StepUp { to: EffectiveQuality, reason: String },
}

impl AdaptiveAction {
    pub fn is_change(&self) -> bool {
        !matches!(self, AdaptiveAction::Hold)
    }
}

/// 画质自适应控制器。
#[derive(Debug, Clone)]
pub struct AdaptiveController {
    plan: Plan,
    mode: QualityMode,
    ladder: QualityLadder,
    profile: QualityProfile,
    /// 是否已应用"保清晰度、降帧率"的裁剪。
    trimmed: bool,
    /// 是否已降到码率地板（最低档仍不足时的最后手段）。
    bitrate_floor: bool,
    bad_streak: u32,
    good_streak: u32,
    thresholds: AdaptiveThresholds,
    last_change_ms: u64,
}

impl AdaptiveController {
    pub fn new(plan: Plan, mode: QualityMode, at_ms: u64) -> Self {
        let ladder = QualityLadder::for_plan(plan);
        let profile = ladder.initial(mode);
        Self {
            plan,
            mode,
            ladder,
            profile,
            trimmed: false,
            bitrate_floor: false,
            bad_streak: 0,
            good_streak: 0,
            thresholds: AdaptiveThresholds::default(),
            last_change_ms: at_ms,
        }
    }

    pub fn with_thresholds(mut self, thresholds: AdaptiveThresholds) -> Self {
        self.thresholds = thresholds;
        self
    }

    /// 用户切换画质模式：重置到该模式的初始档位。
    pub fn set_mode(&mut self, mode: QualityMode, at_ms: u64) {
        self.mode = mode;
        self.profile = self.ladder.initial(mode);
        self.trimmed = false;
        self.bitrate_floor = false;
        self.bad_streak = 0;
        self.good_streak = 0;
        self.last_change_ms = at_ms;
    }

    pub fn plan(&self) -> Plan {
        self.plan
    }

    pub fn mode(&self) -> QualityMode {
        self.mode
    }

    pub fn profile(&self) -> QualityProfile {
        self.profile
    }

    pub fn is_trimmed(&self) -> bool {
        self.trimmed
    }

    pub fn bitrate_floor(&self) -> bool {
        self.bitrate_floor
    }

    pub fn bad_streak(&self) -> u32 {
        self.bad_streak
    }

    pub fn good_streak(&self) -> u32 {
        self.good_streak
    }

    /// 当前实际生效的画质。
    pub fn effective(&self) -> EffectiveQuality {
        let fps = if self.trimmed {
            (self.profile.fps() * 2 / 3).max(15)
        } else {
            self.profile.fps()
        };
        let (lo, _hi) = self.profile.bitrate_kbps();
        let target_kbps = if self.bitrate_floor {
            lo
        } else {
            self.profile.target_kbps(self.mode)
        };
        EffectiveQuality {
            profile: self.profile,
            width: self.profile.width(),
            height: self.profile.height(),
            fps,
            target_kbps,
        }
    }

    /// 送入一次网络采样，返回决策。
    pub fn observe(&mut self, sample: &NetworkSample) -> AdaptiveAction {
        if self.is_bad(sample) {
            self.bad_streak = self.bad_streak.saturating_add(1);
            self.good_streak = 0;
        } else if self.is_good(sample) {
            self.good_streak = self.good_streak.saturating_add(1);
            self.bad_streak = 0;
        } else {
            // 中间地带：中断"变差"的连续计数，但不计入"变好"
            self.bad_streak = 0;
        }

        let ready = sample.ts_ms.saturating_sub(self.last_change_ms) >= self.thresholds.cooldown_ms;

        if self.bad_streak >= self.thresholds.bad_samples && ready {
            if let Some(reason) = self.apply_degrade() {
                self.bad_streak = 0;
                self.good_streak = 0;
                self.last_change_ms = sample.ts_ms;
                return AdaptiveAction::StepDown { to: self.effective(), reason: reason.into() };
            }
        }

        if self.good_streak >= self.thresholds.good_samples && ready {
            if let Some(reason) = self.apply_recover() {
                self.bad_streak = 0;
                self.good_streak = 0;
                self.last_change_ms = sample.ts_ms;
                return AdaptiveAction::StepUp { to: self.effective(), reason: reason.into() };
            }
        }

        AdaptiveAction::Hold
    }

    fn is_bad(&self, s: &NetworkSample) -> bool {
        s.rtt_ms > self.thresholds.bad_rtt_ms
            || s.jitter_ms > self.thresholds.bad_jitter_ms
            || s.loss_ratio > self.thresholds.bad_loss_ratio
    }

    fn is_good(&self, s: &NetworkSample) -> bool {
        s.rtt_ms <= self.thresholds.good_rtt_ms
            && s.loss_ratio <= self.thresholds.good_loss_ratio
            && s.jitter_ms <= self.thresholds.bad_jitter_ms
    }

    /// 应用一次降级，返回人类可读的原因；无可降时返回 `None`。
    fn apply_degrade(&mut self) -> Option<&'static str> {
        if !self.trimmed && self.profile.fps() > 15 {
            self.trimmed = true;
            return Some("网络波动，优先降低帧率以保持清晰度");
        }
        let down = self.ladder.step_down(self.profile);
        if down != self.profile {
            self.profile = down;
            self.trimmed = false;
            return Some("网络持续波动，下调分辨率");
        }
        if !self.bitrate_floor {
            self.bitrate_floor = true;
            return Some("已到最低档位，下调码率与压缩质量");
        }
        None
    }

    /// 应用一次回升，返回原因；无可升时返回 `None`。
    fn apply_recover(&mut self) -> Option<&'static str> {
        if self.bitrate_floor {
            self.bitrate_floor = false;
            return Some("网络恢复，码率回升");
        }
        if self.trimmed {
            self.trimmed = false;
            return Some("网络恢复，帧率回升");
        }
        let up = self.ladder.step_up(self.profile);
        if up != self.profile {
            self.profile = up;
            return Some("网络稳定，画质回升");
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bad(ts: u64) -> NetworkSample {
        NetworkSample::new(ts, 260.0, 80.0, 0.09)
    }

    fn good(ts: u64) -> NetworkSample {
        NetworkSample::new(ts, 40.0, 5.0, 0.0)
    }

    /// 连续送入同一种采样，收集过程中产生的所有非 Hold 决策。
    fn feed(c: &mut AdaptiveController, sample: NetworkSample, times: u32) -> Vec<AdaptiveAction> {
        let mut out = Vec::new();
        for i in 0..times {
            let s = NetworkSample { ts_ms: sample.ts_ms + i as u64 * 500, ..sample };
            let a = c.observe(&s);
            if a.is_change() {
                out.push(a);
            }
        }
        out
    }

    #[test]
    fn starts_at_standard_for_free_auto() {
        let c = AdaptiveController::new(Plan::Free, QualityMode::Auto, 0);
        assert_eq!(c.profile(), QualityProfile::Standard);
        assert_eq!(c.effective().fps, 30);
        assert_eq!(c.effective().width, 1920);
    }

    #[test]
    fn degrade_trims_fps_before_resolution() {
        let mut c = AdaptiveController::new(Plan::Free, QualityMode::Auto, 0);
        let changes = feed(&mut c, bad(5_000), 6);
        // 第一跳必须是"帧率裁剪"：仍是 1080P，帧率 30→20
        match &changes[0] {
            AdaptiveAction::StepDown { to, .. } => {
                assert_eq!(to.width, 1920, "应先保清晰度");
                assert_eq!(to.fps, 20);
                assert_eq!(to.profile, QualityProfile::Standard);
            }
            other => panic!("期望降帧率，实际 {other:?}"),
        }
    }

    #[test]
    fn continued_degrade_lowers_resolution_then_bitrate() {
        let mut c = AdaptiveController::new(Plan::Free, QualityMode::Auto, 0);
        let changes = feed(&mut c, bad(5_000), 40);
        // 依次应出现：帧率裁剪 → 分辨率下调 → … → 最终码率地板
        assert!(changes.iter().any(|a| matches!(
            a,
            AdaptiveAction::StepDown { to, .. } if to.width < 1920
        )));
        assert!(c.bitrate_floor(), "持续劣化最终应降到码率地板");
        assert_eq!(c.profile(), QualityProfile::DataSaver);
    }

    #[test]
    fn free_plan_never_exceeds_ceiling_after_recovery() {
        let mut c = AdaptiveController::new(Plan::Free, QualityMode::Auto, 0);
        // 先劣化到底
        feed(&mut c, bad(5_000), 40);
        // 再长时间恢复
        feed(&mut c, good(200_000), 300);
        assert!(
            c.profile().rank() <= QualityProfile::Standard.rank(),
            "免费档不得越权到 60fps 档位"
        );
    }

    #[test]
    fn hysteresis_prevents_flapping_on_alternating_samples() {
        let mut c = AdaptiveController::new(Plan::Free, QualityMode::Auto, 0);
        let mut ts = 10_000u64;
        let mut changes = 0;
        for i in 0..200 {
            let s = if i % 2 == 0 { bad(ts) } else { good(ts) };
            // 交替采样永远无法连续达到 5 次差或 20 次好
            if c.observe(&s).is_change() {
                changes += 1;
            }
            ts += 500;
        }
        assert_eq!(changes, 0, "阈值附近交替的采样不应触发任何画质变更");
        assert_eq!(c.profile(), QualityProfile::Standard);
    }

    #[test]
    fn cooldown_blocks_rapid_successive_changes() {
        let mut c = AdaptiveController::new(Plan::Free, QualityMode::Auto, 0);
        // 10 次"差"，但时间只前进 100ms/次，冷却 4000ms，所以最多只允许一次降档
        let mut changes = 0;
        for i in 0..10 {
            let s = NetworkSample::new(5_000 + i * 100, 300.0, 90.0, 0.1);
            if c.observe(&s).is_change() {
                changes += 1;
            }
        }
        assert_eq!(changes, 1);
    }

    #[test]
    fn recovery_requires_more_good_samples_than_degrade() {
        let t = AdaptiveThresholds { bad_samples: 3, good_samples: 10, ..Default::default() };
        let mut c = AdaptiveController::new(Plan::Pro, QualityMode::Auto, 0).with_thresholds(t);
        // 用 3 次差采样降一档
        let mut ts = 5_000;
        for _ in 0..3 {
            c.observe(&NetworkSample::new(ts, 300.0, 90.0, 0.1));
            ts += 500;
        }
        assert!(c.is_trimmed(), "3 次差采样应触发降档");
        // 同样数量的好采样不足以恢复
        let before = c.profile();
        for _ in 0..3 {
            c.observe(&good(ts));
            ts += 500;
        }
        assert_eq!(c.profile(), before, "恢复窗口更长，不应立刻升档");
    }

    #[test]
    fn set_mode_clear_jumps_to_ceiling() {
        let mut c = AdaptiveController::new(Plan::Pro, QualityMode::Auto, 0);
        c.set_mode(QualityMode::Clear, 1_000);
        assert_eq!(c.profile(), QualityProfile::Ultra);
        c.set_mode(QualityMode::Smooth, 2_000);
        assert_eq!(c.profile(), QualityProfile::DataSaver);
    }
}

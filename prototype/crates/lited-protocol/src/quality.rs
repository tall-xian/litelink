//! 画质档位、码率阶梯与权益上限。
//!
//! 码率阶梯直接取自技术文档 §6.3；权益上限取自产品文档 §1.4 / §4.1：
//! 免费档 1080P/30，Pro 档 1080P/60 与 2K/60。

use serde::{Deserialize, Serialize};

/// 套餐档位。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Plan {
    Free,
    Pro,
    Team,
}

impl Plan {
    pub fn label(&self) -> &'static str {
        match self {
            Plan::Free => "免费版",
            Plan::Pro => "Pro",
            Plan::Team => "Team",
        }
    }

    /// 该套餐允许的最高画质档位。
    pub fn ceiling(&self) -> QualityProfile {
        match self {
            Plan::Free => QualityProfile::Standard,
            Plan::Pro | Plan::Team => QualityProfile::Ultra,
        }
    }

    pub fn allows(&self, profile: QualityProfile) -> bool {
        profile.rank() <= self.ceiling().rank()
    }

    /// 免费档不限时长（产品核心承诺），这里只表达画质/帧率上限。
    pub fn unlimited_duration(&self) -> bool {
        true
    }
}

/// 用户在画质菜单里的选择（产品文档 §4.1「自动 / 清晰 / 流畅」）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QualityMode {
    /// 自动：跟随网络自适应（仍受套餐上限约束）
    Auto,
    /// 清晰：优先分辨率与清晰度，码率上限拉满
    Clear,
    /// 流畅：优先帧率与流畅度，分辨率下调
    Smooth,
}

impl Default for QualityMode {
    fn default() -> Self {
        QualityMode::Auto
    }
}

/// 画质档位（对应技术文档 §6.3 的五行阶梯）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QualityProfile {
    /// 省流 540P/15 · 0.5–1 Mbps
    DataSaver,
    /// 流畅 720P/30 · 1–2 Mbps
    Smooth,
    /// 标准 1080P/30 · 1.5–3 Mbps（免费档默认）
    Standard,
    /// 高清 1080P/60 · 3–6 Mbps（Pro）
    High,
    /// 超清 2K/60 · 6–10 Mbps（Pro）
    Ultra,
}

impl QualityProfile {
    /// 阶梯序号，从 0 开始递增。
    pub fn rank(&self) -> u8 {
        match self {
            QualityProfile::DataSaver => 0,
            QualityProfile::Smooth => 1,
            QualityProfile::Standard => 2,
            QualityProfile::High => 3,
            QualityProfile::Ultra => 4,
        }
    }

    pub fn from_rank(rank: u8) -> QualityProfile {
        match rank.min(4) {
            0 => QualityProfile::DataSaver,
            1 => QualityProfile::Smooth,
            2 => QualityProfile::Standard,
            3 => QualityProfile::High,
            _ => QualityProfile::Ultra,
        }
    }

    /// 枚举全部档位（升序）。
    pub const ALL: [QualityProfile; 5] = [
        QualityProfile::DataSaver,
        QualityProfile::Smooth,
        QualityProfile::Standard,
        QualityProfile::High,
        QualityProfile::Ultra,
    ];

    pub fn width(&self) -> u32 {
        match self {
            QualityProfile::DataSaver => 960,
            QualityProfile::Smooth => 1280,
            QualityProfile::Standard => 1920,
            QualityProfile::High => 1920,
            QualityProfile::Ultra => 2560,
        }
    }

    pub fn height(&self) -> u32 {
        match self {
            QualityProfile::DataSaver => 540,
            QualityProfile::Smooth => 720,
            QualityProfile::Standard => 1080,
            QualityProfile::High => 1080,
            QualityProfile::Ultra => 1440,
        }
    }

    pub fn fps(&self) -> u32 {
        match self {
            QualityProfile::DataSaver => 15,
            QualityProfile::Smooth => 30,
            QualityProfile::Standard => 30,
            QualityProfile::High => 60,
            QualityProfile::Ultra => 60,
        }
    }

    /// 码率区间（kbps），低值用于弱网，高值用于清晰优先。
    pub fn bitrate_kbps(&self) -> (u32, u32) {
        match self {
            QualityProfile::DataSaver => (500, 1_000),
            QualityProfile::Smooth => (1_000, 2_000),
            QualityProfile::Standard => (1_500, 3_000),
            QualityProfile::High => (3_000, 6_000),
            QualityProfile::Ultra => (6_000, 10_000),
        }
    }

    /// 目标码率：清晰模式取上界，流畅模式取下界，其余取中值。
    pub fn target_kbps(&self, mode: QualityMode) -> u32 {
        let (lo, hi) = self.bitrate_kbps();
        match mode {
            QualityMode::Clear => hi,
            QualityMode::Smooth => lo,
            QualityMode::Auto => (lo + hi) / 2,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            QualityProfile::DataSaver => "省流 540P/15",
            QualityProfile::Smooth => "流畅 720P/30",
            QualityProfile::Standard => "标准 1080P/30",
            QualityProfile::High => "高清 1080P/60",
            QualityProfile::Ultra => "超清 2K/60",
        }
    }

    pub fn resolution_label(&self) -> String {
        format!("{}×{}", self.width(), self.height())
    }

    /// 降一级（已被前级 clamp）。技术文档 §6.5：先降帧率、再降分辨率。
    pub fn step_down(&self) -> QualityProfile {
        QualityProfile::from_rank(self.rank().saturating_sub(1))
    }

    /// 升一级。
    pub fn step_up(&self) -> QualityProfile {
        QualityProfile::from_rank(self.rank() + 1)
    }

    /// 约束到套餐上限。
    pub fn clamp_to(&self, plan: Plan) -> QualityProfile {
        if plan.allows(*self) {
            *self
        } else {
            plan.ceiling()
        }
    }
}

/// 某个套餐下的可用画质阶梯（升序），并提供升降级查询。
#[derive(Debug, Clone)]
pub struct QualityLadder {
    levels: Vec<QualityProfile>,
}

impl QualityLadder {
    pub fn for_plan(plan: Plan) -> Self {
        let ceiling = plan.ceiling().rank();
        let levels = QualityProfile::ALL
            .into_iter()
            .filter(|p| p.rank() <= ceiling)
            .collect();
        Self { levels }
    }

    pub fn levels(&self) -> &[QualityProfile] {
        &self.levels
    }

    pub fn ceiling(&self) -> QualityProfile {
        *self.levels.last().expect("阶梯至少含一档")
    }

    /// 给定模式的初始档位。
    pub fn initial(&self, mode: QualityMode) -> QualityProfile {
        match mode {
            QualityMode::Clear => self.ceiling(),
            QualityMode::Smooth => self.levels.first().copied().unwrap_or(self.ceiling()),
            QualityMode::Auto => {
                // 自动模式从"标准"起步；若套餐不支持则取上限
                self.levels
                    .iter()
                    .rev()
                    .find(|p| p.rank() <= QualityProfile::Standard.rank())
                    .copied()
                    .unwrap_or(self.ceiling())
            }
        }
    }

    pub fn step_down(&self, from: QualityProfile) -> QualityProfile {
        let idx = self.levels.iter().position(|p| *p == from).unwrap_or(0);
        self.levels[idx.saturating_sub(1)]
    }

    pub fn step_up(&self, from: QualityProfile) -> QualityProfile {
        let idx = self.levels.iter().position(|p| *p == from).unwrap_or(0);
        let next = (idx + 1).min(self.levels.len() - 1);
        self.levels[next]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn free_plan_cannot_use_60fps() {
        assert!(!Plan::Free.allows(QualityProfile::High));
        assert!(!Plan::Free.allows(QualityProfile::Ultra));
        assert!(Plan::Free.allows(QualityProfile::Standard));
        assert!(Plan::Pro.allows(QualityProfile::Ultra));
    }

    #[test]
    fn clamp_downgrades_to_plan_ceiling() {
        assert_eq!(
            QualityProfile::Ultra.clamp_to(Plan::Free),
            QualityProfile::Standard
        );
        assert_eq!(
            QualityProfile::Ultra.clamp_to(Plan::Pro),
            QualityProfile::Ultra
        );
    }

    #[test]
    fn free_ladder_has_three_levels() {
        let ladder = QualityLadder::for_plan(Plan::Free);
        assert_eq!(ladder.levels().len(), 3);
        assert_eq!(ladder.ceiling(), QualityProfile::Standard);
        assert_eq!(ladder.step_up(QualityProfile::Standard), QualityProfile::Standard);
        assert_eq!(ladder.step_down(QualityProfile::Standard), QualityProfile::Smooth);
    }

    #[test]
    fn bitrate_target_follows_mode() {
        let p = QualityProfile::Standard;
        assert_eq!(p.target_kbps(QualityMode::Clear), 3_000);
        assert_eq!(p.target_kbps(QualityMode::Smooth), 1_500);
        assert_eq!(p.target_kbps(QualityMode::Auto), 2_250);
    }

    #[test]
    fn ladder_is_monotonic() {
        let ladder = QualityLadder::for_plan(Plan::Pro);
        let levels = ladder.levels();
        for w in levels.windows(2) {
            assert!(w[0].rank() < w[1].rank());
        }
    }
}

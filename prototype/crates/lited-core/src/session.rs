//! 会话编排：状态机推进、权限矩阵、画质策略、链路统计与审计。
//!
//! 本模块是"会话的大脑"：被控端模拟器 `sessiond` 与（未来的）Tauri 客户端
//! 都通过它驱动会话，并把它产生的 [`ServerEvent`] 推送给 UI。
//! 它不直接做 IO，因此可被完整单测覆盖。

use std::collections::BTreeMap;

use lited_protocol::ids::SessionId;
use lited_protocol::message::{
    AuditEvent, LinkType, NoticeLevel, PermissionKey, PermissionState, ServerEvent, SessionPhase,
    StatsSnapshot,
};
use lited_protocol::quality::{Plan, QualityMode, QualityProfile};
use lited_security::AuditChain;
use lited_transport::LinkStats;

use crate::adaptive::{AdaptiveAction, AdaptiveController, EffectiveQuality, NetworkSample};

/// 一次远控会话的运行时状态。
#[derive(Debug)]
pub struct SessionEngine {
    session_id: SessionId,
    plan: Plan,
    mode: QualityMode,
    phase: SessionPhase,
    link: LinkType,
    started_ms: u64,
    ended_ms: Option<u64>,
    permissions: BTreeMap<PermissionKey, PermissionState>,
    adaptive: AdaptiveController,
    stats: LinkStats,
    frames: u64,
    max_rtt_ms: f32,
    audit: AuditChain,
}

impl SessionEngine {
    pub fn new(session_id: SessionId, plan: Plan, mode: QualityMode, at_ms: u64) -> Self {
        let mut permissions = BTreeMap::new();
        for key in PermissionKey::ALL {
            permissions.insert(key, key.default_state());
        }
        let mut engine = Self {
            session_id,
            plan,
            mode,
            phase: SessionPhase::Idle,
            link: LinkType::Direct,
            started_ms: at_ms,
            ended_ms: None,
            permissions,
            adaptive: AdaptiveController::new(plan, mode, at_ms),
            stats: LinkStats::default(),
            frames: 0,
            max_rtt_ms: 0.0,
            audit: AuditChain::new(),
        };
        engine.audit.append(at_ms, "session.created", "system", "会话引擎初始化");
        engine
    }

    // ---- 状态机 ----

    /// 推进到任意阶段，返回应发往 UI 的 `Phase` 事件。
    pub fn set_phase(
        &mut self,
        phase: SessionPhase,
        at_ms: u64,
        detail: impl Into<String>,
    ) -> ServerEvent {
        self.phase = phase;
        ServerEvent::Phase { phase, at_ms, detail: detail.into() }
    }

    /// 用户点击"连接"：进入解析地址阶段。
    pub fn begin(&mut self, at_ms: u64) -> ServerEvent {
        self.audit.append(at_ms, "session.start", "controller", "发起远控连接");
        self.set_phase(SessionPhase::Resolve, at_ms, "解析目标设备地址")
    }

    /// 进入会话中阶段。
    pub fn activate(&mut self, at_ms: u64) -> ServerEvent {
        self.set_phase(SessionPhase::Active, at_ms, "会话已建立")
    }

    /// 进入重连阶段。
    pub fn reconnecting(&mut self, at_ms: u64, detail: impl Into<String>) -> ServerEvent {
        self.audit.append(at_ms, "session.reconnect", "system", "链路中断，开始重连");
        self.set_phase(SessionPhase::Reconnecting, at_ms, detail)
    }

    /// 正常结束，返回 `Ended` 汇总事件。
    pub fn end(&mut self, reason: impl Into<String>, at_ms: u64) -> ServerEvent {
        let reason = reason.into();
        self.audit.append(at_ms, "session.end", "system", reason.clone());
        self.phase = SessionPhase::Ended;
        self.ended_ms = Some(at_ms);
        ServerEvent::Ended {
            reason,
            duration_ms: at_ms.saturating_sub(self.started_ms),
            avg_rtt_ms: self.stats.rtt_ms(),
            bytes: self.stats.sent_bytes(),
            frames: self.frames,
        }
    }

    /// 失败：同时给出 `Phase` 与 `Notice` 两个事件。
    pub fn fail(&mut self, detail: impl Into<String>, at_ms: u64) -> (ServerEvent, ServerEvent) {
        let detail = detail.into();
        self.audit.append(at_ms, "session.failed", "system", detail.clone());
        self.phase = SessionPhase::Failed;
        (
            ServerEvent::Phase { phase: SessionPhase::Failed, at_ms, detail: detail.clone() },
            ServerEvent::Notice { level: NoticeLevel::Error, text: detail },
        )
    }

    // ---- 权限 ----

    pub fn permissions(&self) -> &BTreeMap<PermissionKey, PermissionState> {
        &self.permissions
    }

    pub fn permission(&self, key: PermissionKey) -> PermissionState {
        self.permissions.get(&key).copied().unwrap_or(PermissionState::Deny)
    }

    /// 修改权限；无变化时返回 `None`。
    pub fn set_permission(
        &mut self,
        key: PermissionKey,
        value: PermissionState,
        by_peer: bool,
        at_ms: u64,
    ) -> Option<ServerEvent> {
        if self.permission(key) == value {
            return None;
        }
        self.permissions.insert(key, value);
        self.audit.append(
            at_ms,
            "permission.change",
            if by_peer { "controlled" } else { "controller" },
            format!("{} → {}", key.label(), value.label()),
        );
        Some(ServerEvent::Permission { key, value, by_peer })
    }

    // ---- 画质与统计 ----

    pub fn mode(&self) -> QualityMode {
        self.mode
    }

    pub fn effective_quality(&self) -> EffectiveQuality {
        self.adaptive.effective()
    }

    /// 切换画质模式（用户手动选择）。
    pub fn set_mode(&mut self, mode: QualityMode, at_ms: u64) {
        self.mode = mode;
        self.adaptive.set_mode(mode, at_ms);
    }

    /// 送入网络采样并更新统计，返回自适应决策。
    pub fn observe(&mut self, sample: NetworkSample) -> AdaptiveAction {
        self.stats.record_rtt(sample.rtt_ms);
        if sample.rtt_ms > self.max_rtt_ms {
            self.max_rtt_ms = sample.rtt_ms;
        }
        self.adaptive.observe(&sample)
    }

    pub fn record_frame(&mut self, bytes: usize, encode_ms: f32) {
        self.frames = self.frames.saturating_add(1);
        self.stats.record_frame_sent(bytes, encode_ms);
    }

    pub fn record_dropped(&mut self) {
        self.stats.record_frame_dropped();
    }

    /// 构造 `Quality` 事件（附带本次变更原因）。
    pub fn quality_event(&self, reason: impl Into<String>) -> ServerEvent {
        let eq = self.adaptive.effective();
        ServerEvent::Quality {
            mode: self.mode,
            profile: eq.profile,
            width: eq.width,
            height: eq.height,
            fps: eq.fps,
            target_kbps: eq.target_kbps,
            reason: reason.into(),
        }
    }

    /// 生成快照，供 UI 的链路徽章与会话信息面板消费。
    pub fn snapshot(&self, at_ms: u64) -> StatsSnapshot {
        let eq = self.adaptive.effective();
        let elapsed = at_ms.saturating_sub(self.started_ms);
        StatsSnapshot {
            ts_ms: at_ms,
            link: self.link,
            rtt_ms: self.stats.rtt_ms().round() as u32,
            jitter_ms: self.stats.jitter_ms().round() as u32,
            loss_pct: self.stats.loss_ratio() * 100.0,
            fps: if self.phase == SessionPhase::Active { eq.fps } else { 0 },
            mbps: self.stats.mbps(elapsed),
            encode_ms: self.stats.encode_ms(),
            decode_ms: self.stats.decode_ms(),
            dropped_frames: self.stats.dropped_frames(),
            bytes: self.stats.sent_bytes(),
            profile: eq.profile,
        }
    }

    // ---- 审计 ----

    pub fn audit(&self) -> &AuditChain {
        &self.audit
    }

    /// 追加一条审计事件并返回它。
    pub fn audit_append(
        &mut self,
        kind: impl Into<String>,
        actor: impl Into<String>,
        detail: impl Into<String>,
        at_ms: u64,
    ) -> AuditEvent {
        self.audit.append(at_ms, kind, actor, detail)
    }

    // ---- 访问器 ----

    pub fn session_id(&self) -> &SessionId {
        &self.session_id
    }

    pub fn phase(&self) -> SessionPhase {
        self.phase
    }

    pub fn plan(&self) -> Plan {
        self.plan
    }

    pub fn link(&self) -> LinkType {
        self.link
    }

    pub fn set_link(&mut self, link: LinkType) {
        self.link = link;
    }

    pub fn started_ms(&self) -> u64 {
        self.started_ms
    }

    pub fn ended_ms(&self) -> Option<u64> {
        self.ended_ms
    }

    pub fn frames(&self) -> u64 {
        self.frames
    }

    pub fn max_rtt_ms(&self) -> f32 {
        self.max_rtt_ms
    }

    pub fn profile(&self) -> QualityProfile {
        self.adaptive.profile()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn engine() -> SessionEngine {
        SessionEngine::new(SessionId::generate(), Plan::Free, QualityMode::Auto, 1_000)
    }

    #[test]
    fn default_permissions_follow_policy() {
        let e = engine();
        assert_eq!(e.permission(PermissionKey::Input), PermissionState::Allow);
        assert_eq!(e.permission(PermissionKey::Audio), PermissionState::Deny);
    }

    #[test]
    fn permission_change_emits_once() {
        let mut e = engine();
        let ev = e.set_permission(PermissionKey::File, PermissionState::Deny, false, 2_000);
        assert!(ev.is_some());
        // 再次设置相同值不应产生事件
        assert!(e
            .set_permission(PermissionKey::File, PermissionState::Deny, false, 2_100)
            .is_none());
        // 审计链应记录一次权限变更
        assert!(e.audit().events().iter().any(|ev| ev.kind == "permission.change"));
        assert!(e.audit().verify().is_ok());
    }

    #[test]
    fn phase_machine_reaches_active() {
        let mut e = engine();
        e.begin(2_000);
        assert_eq!(e.phase(), SessionPhase::Resolve);
        e.set_phase(SessionPhase::Confirm, 2_100, "等待被控端确认");
        e.set_phase(SessionPhase::Handshake, 2_200, "安全握手");
        e.set_phase(SessionPhase::Punch, 2_300, "建立链路");
        e.set_phase(SessionPhase::FirstFrame, 2_400, "等待首帧");
        e.activate(2_500);
        assert_eq!(e.phase(), SessionPhase::Active);
    }

    #[test]
    fn snapshot_fps_is_zero_before_active() {
        let e = engine();
        assert_eq!(e.snapshot(2_000).fps, 0);
    }

    #[test]
    fn end_reports_duration_and_frames() {
        let mut e = engine();
        e.begin(2_000);
        e.activate(3_000);
        e.record_frame(120_000, 4.0);
        e.record_frame(90_000, 4.0);
        let ev = e.end("用户主动断开", 63_000);
        match ev {
            ServerEvent::Ended { duration_ms, frames, bytes, .. } => {
                assert_eq!(duration_ms, 62_000);
                assert_eq!(frames, 2);
                assert_eq!(bytes, 210_000);
            }
            other => panic!("期望 Ended，实际 {other:?}"),
        }
        assert_eq!(e.phase(), SessionPhase::Ended);
        assert!(e.ended_ms().is_some());
    }

    #[test]
    fn fail_returns_phase_and_notice() {
        let mut e = engine();
        let (phase, notice) = e.fail("临时密码错误", 5_000);
        assert!(matches!(phase, ServerEvent::Phase { phase: SessionPhase::Failed, .. }));
        assert!(matches!(notice, ServerEvent::Notice { level: NoticeLevel::Error, .. }));
        assert!(e.audit().events().iter().any(|ev| ev.kind == "session.failed"));
    }

    #[test]
    fn sustained_bad_network_lowers_effective_quality() {
        let mut e = engine();
        e.activate(2_000);
        let before = e.effective_quality();
        let mut ts = 10_000;
        for _ in 0..8 {
            e.observe(NetworkSample::new(ts, 300.0, 90.0, 0.12));
            ts += 1_000;
        }
        let after = e.effective_quality();
        assert!(
            after.fps < before.fps || after.width < before.width,
            "持续弱网应降低生效画质：{before:?} -> {after:?}"
        );
        // 统计里的 RTT 应被记录
        assert!(e.snapshot(ts).rtt_ms > 0);
    }

    #[test]
    fn quality_event_carries_effective_parameters() {
        let e = engine();
        match e.quality_event("初始画质") {
            ServerEvent::Quality { profile, width, fps, .. } => {
                assert_eq!(profile, QualityProfile::Standard);
                assert_eq!(width, 1920);
                assert_eq!(fps, 30);
            }
            other => panic!("期望 Quality，实际 {other:?}"),
        }
    }
}

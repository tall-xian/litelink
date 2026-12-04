//! 会话织物（session fabric）：把一次远控会话的整条链路串起来。
//!
//! 采集（[`FrameSource`]）→ 编码（[`JpegEncoder`]）→ ICE 选路
//! → 画质自适应（[`SessionEngine`]）→ 产出 [`ServerEvent`] 给控制端 UI。
//!
//! 采集源通过工厂注入，因此同一套会话逻辑可以跑在两种实现上：
//! - 无屏幕权限的 CI / 演示环境：`SyntheticDesktop`（软件光栅化合成桌面）；
//! - 桌面客户端：真实屏幕采集（macOS ScreenCaptureKit / Windows DXGI）。
//!
//! 这样会话状态机、权限、自适应、审计与统计只需实现一次。

use std::collections::VecDeque;

use lited_media::encoder::CaptureDecision;
use lited_media::{FrameSource, JpegEncoder, StaticDetector, SyntheticDesktop, VideoEncoder};
use lited_protocol::ids::{DeviceId, NineDigitCode, SessionId};
use lited_protocol::message::{
    ClientCommand, DeviceInfo, LinkType, NoticeLevel, SelectedPath, ServerEvent, SessionPhase,
    SimKind, StatsSnapshot,
};
use lited_protocol::quality::{Plan, QualityLadder, QualityMode, QualityProfile};
use lited_security::{AttemptGuard, TempPassword};
use lited_transport::{candidates_for, perform_check, NetworkProfile, NatType};

use crate::adaptive::{AdaptiveAction, NetworkSample};
use crate::session::SessionEngine;

/// 采集源工厂：按画质档位与启动时间创建采集源。
///
/// 画质切换时会被重新调用（分辨率随之变化）。工厂与产出的采集源都必须
/// `Send`，因此会话可以在 tokio 任务或后台线程中跨 await 持有。
pub type SourceFactory =
    Box<dyn Fn(&QualityProfile, u64) -> Box<dyn FrameSource + Send> + Send + Sync>;

/// 默认工厂：合成桌面（无屏幕权限也能跑通整条链路）。
pub fn synthetic_factory() -> SourceFactory {
    Box::new(|profile: &QualityProfile, at_ms: u64| -> Box<dyn FrameSource + Send> {
        Box::new(SyntheticDesktop::for_profile(*profile, at_ms))
    })
}

/// 被控端设备：身份、连接码与临时密码。
#[derive(Debug, Clone)]
pub struct DemoDevice {
    pub info: DeviceInfo,
    pub code: NineDigitCode,
    pub password: TempPassword,
    pub plan: Plan,
}

impl DemoDevice {
    /// 演示设备（固定文案，供 sessiond / 信令服务使用）。
    pub fn new(plan: Plan) -> Self {
        let id = DeviceId::generate();
        let info = DeviceInfo {
            id,
            name: "研发机 · macOS (M-series)".into(),
            os: "macOS 15.2".into(),
            version: "0.1.0-prototype".into(),
            width: 1920,
            height: 1080,
            monitors: 1,
            online: true,
            last_seen_ms: None,
            group: Some("默认分组".into()),
            tags: vec!["演示".into()],
        };
        Self::with_info(info, plan)
    }

    /// 用真实设备信息构造（桌面客户端）。
    pub fn with_info(info: DeviceInfo, plan: Plan) -> Self {
        Self {
            info,
            code: NineDigitCode::generate(),
            password: TempPassword::generate(),
            plan,
        }
    }

    pub fn code_grouped(&self) -> String {
        self.code.grouped()
    }

    pub fn password_str(&self) -> &str {
        self.password.as_str()
    }

    /// 轮换临时密码（产品文档 §4.1）。
    pub fn refresh_password(&mut self) -> String {
        self.password = TempPassword::generate();
        self.password.as_str().to_string()
    }
}

/// 可注入的网络劣化状态（演示用，不参与正式链路）。
#[derive(Debug, Clone, Copy)]
struct SimState {
    loss: f32,
    extra_latency_ms: f32,
    force_relay: bool,
}

impl Default for SimState {
    fn default() -> Self {
        Self { loss: 0.0, extra_latency_ms: 0.0, force_relay: false }
    }
}

/// 一次会话的完整运行时。
pub struct SessionFabric {
    device_info: DeviceInfo,
    device_code: NineDigitCode,
    password: TempPassword,
    guard: AttemptGuard,
    engine: SessionEngine,
    source: Box<dyn FrameSource + Send>,
    factory: SourceFactory,
    encoder: JpegEncoder,
    detector: StaticDetector,
    sim: SimState,
    seq: u64,
    phase_plan: VecDeque<(SessionPhase, u64, String)>,
    phase_deadline_ms: u64,
    selected: Option<SelectedPath>,
    rtt_noise: u64,
    started: bool,
    frame_paced_ms: u64,
    last_stats_ms: u64,
}

impl SessionFabric {
    /// 用合成桌面采集源构建（默认）。
    pub fn new(device: &DemoDevice, mode: QualityMode, at_ms: u64) -> Self {
        Self::with_factory(device, mode, at_ms, synthetic_factory())
    }

    /// 用指定采集源工厂构建（桌面客户端注入真实屏幕采集）。
    pub fn with_factory(
        device: &DemoDevice,
        mode: QualityMode,
        at_ms: u64,
        factory: SourceFactory,
    ) -> Self {
        let profile = quality_for(device.plan, mode);
        Self {
            device_info: device.info.clone(),
            device_code: device.code,
            password: device.password.clone(),
            guard: AttemptGuard::default(),
            engine: SessionEngine::new(SessionId::generate(), device.plan, mode, at_ms),
            source: factory(&profile, at_ms),
            factory,
            encoder: JpegEncoder::new(profile),
            detector: StaticDetector::new(),
            sim: SimState::default(),
            seq: 0,
            phase_plan: VecDeque::new(),
            phase_deadline_ms: at_ms,
            selected: None,
            rtt_noise: 0x9E37_79B9_7F4A_7C15,
            started: false,
            frame_paced_ms: 0,
            last_stats_ms: at_ms,
        }
    }

    pub fn session_id(&self) -> &SessionId {
        self.engine.session_id()
    }

    pub fn engine(&self) -> &SessionEngine {
        &self.engine
    }

    pub fn link(&self) -> LinkType {
        self.engine.link()
    }

    pub fn snapshot(&self, at_ms: u64) -> StatsSnapshot {
        self.engine.snapshot(at_ms)
    }

    /// 当前采集分辨率 (w, h)`。
    pub fn resolution(&self) -> (u32, u32) {
        self.source.resolution()
    }

    /// 处理"连接"指令：校验连接码与密码，成功后进入握手流程。
    pub fn connect(&mut self, code: &str, password: &str, at_ms: u64) -> Vec<ServerEvent> {
        let mut out = Vec::new();

        // 1. 连接码
        match NineDigitCode::parse(code) {
            Ok(c) if c == self.device_code => {}
            Ok(_) => return self.fail_pair("连接码不存在或设备离线", at_ms),
            Err(e) => return self.fail_pair(e.to_string(), at_ms),
        }

        // 2. 锁定检查
        if let Err(e) = self.guard.check(at_ms) {
            return self.fail_pair(e.to_string(), at_ms);
        }

        // 3. 密码
        if !self.password.accepts(password) {
            let err = self.guard.record_failure(at_ms).unwrap_err();
            return self.fail_pair(err.to_string(), at_ms);
        }
        self.guard.record_success();

        // 4. 通过：Hello + 进入握手流程
        self.started = true;
        self.engine.audit_append(
            "auth.success",
            "controller",
            format!("临时密码校验通过 · 剩余尝试 {} 次", self.guard.remaining_attempts()),
            at_ms,
        );
        out.push(ServerEvent::Hello {
            session_id: self.engine.session_id().clone(),
            device: self.device_info.clone(),
            plan: self.engine.plan().label().to_string(),
            server_time_ms: at_ms,
        });
        out.push(self.engine.begin(at_ms));

        self.phase_plan = VecDeque::from([
            (SessionPhase::Confirm, 700, "已发送连接请求，等待被控端确认".to_string()),
            (SessionPhase::Handshake, 600, "X25519 密钥交换 · Ed25519 设备认证".to_string()),
            (SessionPhase::Punch, 1_000, "ICE 候选交换与连通性检查".to_string()),
            (SessionPhase::FirstFrame, 800, "等待首帧".to_string()),
            (SessionPhase::Active, 0, "会话已建立".to_string()),
        ]);
        self.phase_deadline_ms = at_ms;
        out
    }

    /// 时间推进：先跑握手流程，建立后按画质档位持续推帧与上报统计。
    pub fn tick(&mut self, at_ms: u64) -> Vec<ServerEvent> {
        let mut out = Vec::new();
        if !self.started || self.engine.phase().is_terminal() {
            return out;
        }

        // 阶段推进
        if let Some((phase, dwell, detail)) = self.phase_plan.front().cloned() {
            if at_ms >= self.phase_deadline_ms {
                self.phase_plan.pop_front();
                if phase == SessionPhase::Punch {
                    self.negotiate_path(at_ms, &mut out);
                }
                out.push(self.engine.set_phase(phase, at_ms, detail));
                if phase == SessionPhase::Active {
                    out.push(self.engine.quality_event("会话已建立 · 使用初始画质"));
                }
                self.phase_deadline_ms = at_ms + dwell;
                self.last_stats_ms = at_ms;
            }
            return out;
        }

        if self.engine.phase() != SessionPhase::Active {
            return out;
        }

        self.emit_frame(at_ms, &mut out);

        if at_ms.saturating_sub(self.last_stats_ms) >= 500 {
            self.last_stats_ms = at_ms;
            self.sample_network(at_ms, &mut out);
        }
        out
    }

    /// 处理控制端指令。
    pub fn handle(&mut self, cmd: ClientCommand, at_ms: u64) -> Vec<ServerEvent> {
        let mut out = Vec::new();
        match cmd {
            ClientCommand::Connect { code, password } => {
                return self.connect(&code, &password, at_ms);
            }
            ClientCommand::SetQuality { mode } => {
                self.engine.set_mode(mode, at_ms);
                let profile = self.engine.profile();
                self.encoder.set_profile(profile);
                self.source = (self.factory)(&profile, at_ms);
                out.push(self.engine.quality_event(format!("手动切换画质：{}", mode_label(mode))));
            }
            ClientCommand::SetPermission { key, value } => {
                if let Some(ev) = self.engine.set_permission(key, value, false, at_ms) {
                    out.push(ev);
                }
            }
            ClientCommand::Simulate { kind, value } => {
                self.apply_sim(kind, value, at_ms, &mut out);
            }
            ClientCommand::Reconnect => {
                self.engine.set_link(LinkType::Direct);
                out.push(self.engine.reconnecting(at_ms, "手动触发重连，重新协商链路"));
                self.phase_plan = VecDeque::from([
                    (SessionPhase::Handshake, 500, "重新进行安全握手".to_string()),
                    (SessionPhase::Punch, 700, "重新进行候选交换".to_string()),
                    (SessionPhase::Active, 0, "会话已恢复".to_string()),
                ]);
                self.phase_deadline_ms = at_ms;
            }
            ClientCommand::Disconnect => {
                out.push(self.engine.end("用户主动断开", at_ms));
            }
            ClientCommand::Ping { .. } => {
                out.push(ServerEvent::Stats(self.engine.snapshot(at_ms)));
            }
        }
        out
    }

    // ---- 内部 ----

    fn fail_pair(&mut self, detail: impl Into<String>, at_ms: u64) -> Vec<ServerEvent> {
        let (phase, notice) = self.engine.fail(detail, at_ms);
        vec![phase, notice]
    }

    fn negotiate_path(&mut self, at_ms: u64, out: &mut Vec<ServerEvent>) {
        let local = self.local_net();
        let remote = self.remote_net();
        let result = perform_check(&local, &remote, self.sim.force_relay);
        let cands = candidates_for(&local, "192.168.1.23", "stun.lited.io", "turn-huadong");

        self.engine.set_link(result.selected.link);
        self.engine.audit_append(
            "ice.selected",
            "system",
            format!(
                "{} · RTT {}ms{}",
                result.selected.link.label(),
                result.selected.rtt_ms,
                result
                    .selected
                    .relay_reason
                    .as_ref()
                    .map(|r| format!(" · {r}"))
                    .unwrap_or_default()
            ),
            at_ms,
        );

        let local_addrs: Vec<String> = cands
            .iter()
            .filter(|c| c.kind != lited_transport::CandidateKind::Relay)
            .map(|c| c.to_string())
            .collect();
        let remote_addrs =
            vec!["198.51.100.11:51200".to_string(), "turn-huadong:34780".to_string()];

        out.push(ServerEvent::Candidates {
            local: local_addrs,
            remote: remote_addrs,
            selected: result.selected.clone(),
        });
        self.selected = Some(result.selected);
    }

    fn emit_frame(&mut self, at_ms: u64, out: &mut Vec<ServerEvent>) {
        let eq = self.engine.effective_quality();
        let budget = 1_000 / eq.fps.max(1) as u64;
        if at_ms.saturating_sub(self.frame_paced_ms) < budget {
            return;
        }
        self.frame_paced_ms = at_ms;

        let frame = match self.source.capture(at_ms) {
            Ok(f) => f,
            Err(e) => {
                let (phase, notice) = self.engine.fail(format!("采集失败：{e}"), at_ms);
                out.push(phase);
                out.push(notice);
                return;
            }
        };

        if matches!(self.detector.decide(&frame), CaptureDecision::Skipped) {
            return;
        }

        let seq = self.seq + 1;
        let encoded = match self.encoder.encode(&frame, seq) {
            Some(e) => e,
            None => return,
        };
        self.seq = seq;
        self.engine.record_frame(encoded.byte_len(), encoded.encode_ms as f32);

        use base64::Engine as _;
        let data = base64::engine::general_purpose::STANDARD.encode(&encoded.data);
        out.push(ServerEvent::Frame {
            seq,
            ts_ms: at_ms,
            width: encoded.width,
            height: encoded.height,
            codec: "jpeg".into(),
            data,
        });
    }

    fn sample_network(&mut self, at_ms: u64, out: &mut Vec<ServerEvent>) {
        let base = self.selected.as_ref().map(|s| s.rtt_ms).unwrap_or(18) as f32;
        self.rtt_noise = self
            .rtt_noise
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let noise = ((self.rtt_noise >> 33) % 21) as f32 - 10.0;
        let rtt = (base + self.sim.extra_latency_ms + noise).max(1.0);
        let jitter = (noise.abs() + self.sim.loss * 200.0).max(0.5);

        let action = self.engine.observe(NetworkSample::new(at_ms, rtt, jitter, self.sim.loss));
        match action {
            AdaptiveAction::StepDown { to, reason } | AdaptiveAction::StepUp { to, reason } => {
                self.encoder.set_profile(to.profile);
                self.source = (self.factory)(&to.profile, at_ms);
                out.push(self.engine.quality_event(reason));
            }
            AdaptiveAction::Hold => {}
        }

        out.push(ServerEvent::Stats(self.engine.snapshot(at_ms)));
    }

    fn apply_sim(&mut self, kind: SimKind, value: f32, at_ms: u64, out: &mut Vec<ServerEvent>) {
        match kind {
            SimKind::PacketLoss => {
                self.sim.loss = value.clamp(0.0, 1.0);
                out.push(notice(format!("注入丢包 {:.0}%", self.sim.loss * 100.0)));
            }
            SimKind::Latency => {
                self.sim.extra_latency_ms = value.max(0.0);
                out.push(notice(format!("注入额外延迟 {:.0} ms", self.sim.extra_latency_ms)));
            }
            SimKind::ForceRelay => {
                self.sim.force_relay = value >= 0.5;
                let mut inner = Vec::new();
                self.negotiate_path(at_ms, &mut inner);
                out.push(notice(if self.sim.force_relay {
                    "已强制切换到中继链路".into()
                } else {
                    "已恢复直连优先".into()
                }));
                out.extend(inner);
            }
            SimKind::Reset => {
                self.sim = SimState::default();
                self.engine.set_link(LinkType::Direct);
                out.push(notice("已恢复默认网络条件".into()));
            }
        }
    }

    fn local_net(&self) -> NetworkProfile {
        NetworkProfile { nat: NatType::PortRestricted, udp_blocked: false, has_ipv6: false }
    }

    fn remote_net(&self) -> NetworkProfile {
        NetworkProfile { nat: NatType::RestrictedCone, udp_blocked: false, has_ipv6: false }
    }
}

fn notice(text: String) -> ServerEvent {
    ServerEvent::Notice { level: NoticeLevel::Info, text }
}

fn quality_for(plan: Plan, mode: QualityMode) -> QualityProfile {
    QualityLadder::for_plan(plan).initial(mode)
}

fn mode_label(mode: QualityMode) -> &'static str {
    match mode {
        QualityMode::Auto => "自动",
        QualityMode::Clear => "清晰",
        QualityMode::Smooth => "流畅",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fabric() -> (SessionFabric, String, String) {
        let device = DemoDevice::new(Plan::Pro);
        let code = device.code.compact();
        let password = device.password_str().to_string();
        let f = SessionFabric::new(&device, QualityMode::Auto, 0);
        (f, code, password)
    }

    /// 把会话推进到 Active。
    fn drive_to_active(f: &mut SessionFabric, mut ts: u64) -> u64 {
        for _ in 0..40 {
            ts += 300;
            let evs = f.tick(ts);
            if evs
                .iter()
                .any(|e| matches!(e, ServerEvent::Phase { phase: SessionPhase::Active, .. }))
            {
                break;
            }
        }
        ts
    }

    #[test]
    fn wrong_password_fails_with_attempts_left() {
        let (mut f, code, _pw) = fabric();
        let evs = f.connect(&code, "ZZZZZZ", 100);
        assert!(evs
            .iter()
            .any(|e| matches!(e, ServerEvent::Notice { level: NoticeLevel::Error, .. })));
        assert!(f.engine().phase().is_terminal());
    }

    #[test]
    fn wrong_code_fails_fast() {
        let (mut f, _code, pw) = fabric();
        let evs = f.connect("100000000", &pw, 100);
        assert!(evs
            .iter()
            .any(|e| matches!(e, ServerEvent::Phase { phase: SessionPhase::Failed, .. })));
    }

    #[test]
    fn successful_connect_emits_hello_then_reaches_active() {
        let (mut f, code, pw) = fabric();
        let evs = f.connect(&code, &pw, 100);
        assert!(evs.iter().any(|e| matches!(e, ServerEvent::Hello { .. })));
        assert_eq!(f.engine().phase(), SessionPhase::Resolve);

        let ts = drive_to_active(&mut f, 100);
        assert_eq!(f.engine().phase(), SessionPhase::Active);
        assert!(f.selected.is_some());
        let _ = ts;
    }

    #[test]
    fn active_session_streams_frames() {
        let (mut f, code, pw) = fabric();
        f.connect(&code, &pw, 100);
        let mut ts = drive_to_active(&mut f, 100);
        let mut frames = 0;
        for _ in 0..20 {
            ts += 100;
            for ev in f.tick(ts) {
                if matches!(ev, ServerEvent::Frame { .. }) {
                    frames += 1;
                }
            }
        }
        assert!(frames > 0, "会话建立后应持续推帧");
    }

    #[test]
    fn force_relay_switches_link_and_reports_reason() {
        let (mut f, code, pw) = fabric();
        f.connect(&code, &pw, 100);
        let mut ts = drive_to_active(&mut f, 100);
        ts += 500;
        let evs =
            f.handle(ClientCommand::Simulate { kind: SimKind::ForceRelay, value: 1.0 }, ts);
        assert_eq!(f.link(), LinkType::Relay);
        let cand = evs.iter().find_map(|e| match e {
            ServerEvent::Candidates { selected, .. } => Some(selected.clone()),
            _ => None,
        });
        let cand = cand.expect("应下发新的选路结果");
        assert_eq!(cand.link, LinkType::Relay);
        assert!(cand.relay_reason.is_some());
    }

    #[test]
    fn injected_loss_triggers_adaptive_downgrade() {
        let (mut f, code, pw) = fabric();
        f.connect(&code, &pw, 100);
        let mut ts = drive_to_active(&mut f, 100);
        let before = f.engine().effective_quality();
        ts += 500;
        f.handle(ClientCommand::Simulate { kind: SimKind::PacketLoss, value: 0.3 }, ts);
        for _ in 0..30 {
            ts += 500;
            f.tick(ts);
        }
        let after = f.engine().effective_quality();
        assert!(
            after.fps < before.fps || after.width < before.width,
            "持续丢包应触发画质降级：{before:?} -> {after:?}"
        );
    }

    #[test]
    fn permission_change_flows_through_and_is_audited() {
        let (mut f, code, pw) = fabric();
        f.connect(&code, &pw, 100);
        let ts = drive_to_active(&mut f, 100);
        let evs = f.handle(
            ClientCommand::SetPermission {
                key: lited_protocol::message::PermissionKey::Audio,
                value: lited_protocol::message::PermissionState::Allow,
            },
            ts + 100,
        );
        assert!(evs
            .iter()
            .any(|e| matches!(e, ServerEvent::Permission { by_peer: false, .. })));
        assert!(f.engine().audit().verify().is_ok());
    }

    #[test]
    fn disconnect_produces_ended_event() {
        let (mut f, code, pw) = fabric();
        f.connect(&code, &pw, 100);
        let ts = drive_to_active(&mut f, 100);
        let evs = f.handle(ClientCommand::Disconnect, ts + 1_000);
        assert!(evs.iter().any(|e| matches!(e, ServerEvent::Ended { .. })));
        assert!(f.engine().phase().is_terminal());
    }

    #[test]
    fn custom_factory_is_used_for_capture() {
        use std::sync::atomic::{AtomicU32, Ordering};
        use std::sync::Arc;

        let calls = Arc::new(AtomicU32::new(0));
        let counter = calls.clone();
        let factory: SourceFactory = Box::new(move |profile: &QualityProfile, at_ms: u64| {
            counter.fetch_add(1, Ordering::SeqCst);
            Box::new(SyntheticDesktop::for_profile(*profile, at_ms))
        });

        let device = DemoDevice::new(Plan::Free);
        let code = device.code.compact();
        let pw = device.password_str().to_string();
        let mut f = SessionFabric::with_factory(&device, QualityMode::Auto, 0, factory);
        assert_eq!(calls.load(Ordering::SeqCst), 1, "构建时应调用一次工厂");
        f.connect(&code, &pw, 0);
        drive_to_active(&mut f, 0);
        assert!(calls.load(Ordering::SeqCst) >= 1);
    }
}

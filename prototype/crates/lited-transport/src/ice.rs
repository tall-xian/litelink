//! ICE 候选、优先级与选路判定。
//!
//! 技术文档 §0.2 硬约束：**NAT 绝不自研**，但选路结果必须可解释、可展示
//! （产品文档要求中继时给出"为什么"）。本模块把"选路"抽象成纯函数，
//! 便于测试与在 UI 上解释，正式版由 str0m/webrtc-rs 的 ICE agent 填空。

use serde::{Deserialize, Serialize};

use lited_protocol::message::{LinkType, SelectedPath};

/// NAT 类型（NAT 矩阵见技术文档 §11.2）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NatType {
    /// 公网直连
    Open,
    /// 全锥
    FullCone,
    /// 地址限制锥
    RestrictedCone,
    /// 端口限制锥
    PortRestricted,
    /// 对称型
    Symmetric,
    /// 运营商级 NAT
    Cgnat,
}

impl NatType {
    pub fn label(&self) -> &'static str {
        match self {
            NatType::Open => "公网",
            NatType::FullCone => "全锥",
            NatType::RestrictedCone => "地址限制锥",
            NatType::PortRestricted => "端口限制锥",
            NatType::Symmetric => "对称型",
            NatType::Cgnat => "运营商 NAT",
        }
    }

    /// 难以打洞的类型。
    fn is_hard(&self) -> bool {
        matches!(self, NatType::Symmetric | NatType::Cgnat)
    }
}

/// 一端网络的画像。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkProfile {
    pub nat: NatType,
    /// UDP 是否被完全阻断（企业防火墙场景）
    pub udp_blocked: bool,
    pub has_ipv6: bool,
}

impl Default for NetworkProfile {
    fn default() -> Self {
        Self { nat: NatType::PortRestricted, udp_blocked: false, has_ipv6: false }
    }
}

impl NetworkProfile {
    pub fn ideal() -> Self {
        Self { nat: NatType::Open, udp_blocked: false, has_ipv6: true }
    }

    pub fn symmetric() -> Self {
        Self { nat: NatType::Symmetric, udp_blocked: false, has_ipv6: false }
    }

    pub fn corporate_firewall() -> Self {
        Self { nat: NatType::PortRestricted, udp_blocked: true, has_ipv6: false }
    }
}

/// 候选类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CandidateKind {
    /// 本机地址
    Host,
    /// 服务器反射地址（STUN）
    ServerReflexive,
    /// 中继地址（TURN）
    Relay,
}

impl CandidateKind {
    /// RFC 8445 类型优先级（数值越大越优先）。
    pub fn type_preference(&self) -> u32 {
        match self {
            CandidateKind::Host => 126,
            CandidateKind::ServerReflexive => 100,
            CandidateKind::Relay => 0,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            CandidateKind::Host => "本机地址",
            CandidateKind::ServerReflexive => "服务器反射",
            CandidateKind::Relay => "中继",
        }
    }

    fn base_rtt_ms(&self) -> u32 {
        match self {
            CandidateKind::Host => 4,
            CandidateKind::ServerReflexive => 18,
            CandidateKind::Relay => 46,
        }
    }
}

/// 一个 ICE 候选。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Candidate {
    pub kind: CandidateKind,
    pub address: String,
    pub port: u16,
    pub priority: u32,
}

impl std::fmt::Display for Candidate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}({})", self.address, self.port)
    }
}

/// 计算候选优先级：`2^24 * type_pref + 2^8 * local_pref + (256 - component)`。
pub fn compute_priority(kind: CandidateKind, local_preference: u16) -> u32 {
    (1u32 << 24) * kind.type_preference() + (1u32 << 8) * local_preference as u32 + (256 - 1)
}

/// 为一端生成候选列表（host → srflx → relay）。
pub fn candidates_for(profile: &NetworkProfile, local_ip: &str, stun_addr: &str, relay_addr: &str) -> Vec<Candidate> {
    let mut out = Vec::new();
    out.push(Candidate {
        kind: CandidateKind::Host,
        address: local_ip.to_string(),
        port: 49_152,
        priority: compute_priority(CandidateKind::Host, 65_535),
    });
    if !profile.udp_blocked {
        out.push(Candidate {
            kind: CandidateKind::ServerReflexive,
            address: stun_addr.to_string(),
            port: 51_200,
            priority: compute_priority(CandidateKind::ServerReflexive, 65_535),
        });
    }
    out.push(Candidate {
        kind: CandidateKind::Relay,
        address: relay_addr.to_string(),
        port: 34_780,
        priority: compute_priority(CandidateKind::Relay, 65_535),
    });
    out
}

/// 单个候选对的连通性检查结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PairState {
    Succeeded,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairCheck {
    pub local_kind: CandidateKind,
    pub remote_kind: CandidateKind,
    pub state: PairState,
    pub rtt_ms: u32,
}

/// 选路结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IceResult {
    pub selected: SelectedPath,
    pub checks: Vec<PairCheck>,
}

/// 判断两端能否打洞成功。
///
/// 近似规则：UDP 被阻断则不能；双方都是困难 NAT 则不能；一方困难而另一方
/// 既不是公网也不是全锥，则不能。这也是真实 ICE 在对称 NAT 下失败的主因。
pub fn can_punch_through(a: &NetworkProfile, b: &NetworkProfile) -> bool {
    if a.udp_blocked || b.udp_blocked {
        return false;
    }
    let (hard_a, hard_b) = (a.nat.is_hard(), b.nat.is_hard());
    let easy = |n: NatType| matches!(n, NatType::Open | NatType::FullCone);
    if hard_a && hard_b {
        return false;
    }
    if hard_a && !easy(b.nat) {
        return false;
    }
    if hard_b && !easy(a.nat) {
        return false;
    }
    true
}

/// 执行一次候选对检查并选出最优路径。
pub fn perform_check(local: &NetworkProfile, remote: &NetworkProfile, force_relay: bool) -> IceResult {
    let direct_ok = !force_relay && can_punch_through(local, remote);
    let mut checks = Vec::new();

    // host-host
    checks.push(PairCheck {
        local_kind: CandidateKind::Host,
        remote_kind: CandidateKind::Host,
        state: if direct_ok { PairState::Succeeded } else { PairState::Failed },
        rtt_ms: if direct_ok { CandidateKind::Host.base_rtt_ms() } else { 0 },
    });
    // srflx-srflx（打洞路径）
    let srflx_ok = direct_ok && !local.udp_blocked && !remote.udp_blocked;
    checks.push(PairCheck {
        local_kind: CandidateKind::ServerReflexive,
        remote_kind: CandidateKind::ServerReflexive,
        state: if srflx_ok { PairState::Succeeded } else { PairState::Failed },
        rtt_ms: if srflx_ok { CandidateKind::ServerReflexive.base_rtt_ms() } else { 0 },
    });
    // relay-relay（保底）
    checks.push(PairCheck {
        local_kind: CandidateKind::Relay,
        remote_kind: CandidateKind::Relay,
        state: PairState::Succeeded,
        rtt_ms: CandidateKind::Relay.base_rtt_ms(),
    });

    let selected = if direct_ok {
        let host_usable = !local.udp_blocked
            && !remote.udp_blocked
            && matches!(local.nat, NatType::Open)
            && matches!(remote.nat, NatType::Open);
        if host_usable {
            SelectedPath {
                link: LinkType::Direct,
                local: "192.168.1.23:49152".into(),
                remote: "192.168.1.88:49152".into(),
                rtt_ms: CandidateKind::Host.base_rtt_ms(),
                relay_reason: None,
            }
        } else {
            SelectedPath {
                link: LinkType::Direct,
                local: "203.0.113.24:51200".into(),
                remote: "198.51.100.11:51200".into(),
                rtt_ms: CandidateKind::ServerReflexive.base_rtt_ms()
                    + jitter_penalty(local, remote),
                relay_reason: None,
            }
        }
    } else {
        SelectedPath {
            link: LinkType::Relay,
            local: "turn-huadong:34780".into(),
            remote: "turn-huadong:34780".into(),
            rtt_ms: CandidateKind::Relay.base_rtt_ms() + jitter_penalty(local, remote),
            relay_reason: Some(relay_reason_for(local, remote, force_relay)),
        }
    };

    IceResult { selected, checks }
}

/// 为锥型 NAT 增加一点额外单程延迟，让演示数据更接近真实。
fn jitter_penalty(a: &NetworkProfile, b: &NetworkProfile) -> u32 {
    let penalty = |n: NatType| match n {
        NatType::Open => 0,
        NatType::FullCone => 2,
        NatType::RestrictedCone => 5,
        NatType::PortRestricted => 8,
        NatType::Symmetric => 14,
        NatType::Cgnat => 20,
    };
    penalty(a.nat) + penalty(b.nat)
}

fn relay_reason_for(a: &NetworkProfile, b: &NetworkProfile, force_relay: bool) -> String {
    if force_relay {
        return "已手动切换到中继（模拟）".into();
    }
    if a.udp_blocked || b.udp_blocked {
        return "当前网络禁用了 UDP，无法打洞".into();
    }
    if a.nat.is_hard() && b.nat.is_hard() {
        return format!("双方均为{}，无法打洞", if a.nat == b.nat { a.nat.label() } else { "困难 NAT" });
    }
    format!("{} 与 {} 之间打洞失败", a.nat.label(), b.nat.label())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_to_open_is_direct_with_host_candidate() {
        let r = perform_check(&NetworkProfile::ideal(), &NetworkProfile::ideal(), false);
        assert_eq!(r.selected.link, LinkType::Direct);
        assert!(r.selected.relay_reason.is_none());
        assert!(r.selected.local.starts_with("192.168."));
    }

    #[test]
    fn cone_to_cone_punches_through() {
        let a = NetworkProfile { nat: NatType::PortRestricted, ..Default::default() };
        let b = NetworkProfile { nat: NatType::RestrictedCone, ..Default::default() };
        assert!(can_punch_through(&a, &b));
        assert_eq!(perform_check(&a, &b, false).selected.link, LinkType::Direct);
    }

    #[test]
    fn symmetric_to_symmetric_needs_relay() {
        let r = perform_check(&NetworkProfile::symmetric(), &NetworkProfile::symmetric(), false);
        assert_eq!(r.selected.link, LinkType::Relay);
        assert!(r.selected.relay_reason.unwrap().contains("无法打洞"));
    }

    #[test]
    fn symmetric_to_open_still_direct() {
        // 对称 NAT 对端是公网时仍可直连
        assert!(can_punch_through(&NetworkProfile::symmetric(), &NetworkProfile::ideal()));
    }

    #[test]
    fn udp_blocked_forces_relay() {
        let r = perform_check(
            &NetworkProfile::corporate_firewall(),
            &NetworkProfile::ideal(),
            false,
        );
        assert_eq!(r.selected.link, LinkType::Relay);
        assert!(r.selected.relay_reason.unwrap().contains("UDP"));
    }

    #[test]
    fn force_relay_overrides_direct_path() {
        let r = perform_check(&NetworkProfile::ideal(), &NetworkProfile::ideal(), true);
        assert_eq!(r.selected.link, LinkType::Relay);
        assert!(r.selected.local.contains("turn-"));
    }

    #[test]
    fn relay_candidate_always_succeeds() {
        let r = perform_check(&NetworkProfile::symmetric(), &NetworkProfile::symmetric(), false);
        let relay = r
            .checks
            .iter()
            .find(|c| c.local_kind == CandidateKind::Relay)
            .unwrap();
        assert_eq!(relay.state, PairState::Succeeded);
    }

    #[test]
    fn candidate_priority_orders_host_over_relay() {
        let host = compute_priority(CandidateKind::Host, 65_535);
        let srflx = compute_priority(CandidateKind::ServerReflexive, 65_535);
        let relay = compute_priority(CandidateKind::Relay, 65_535);
        assert!(host > srflx);
        assert!(srflx > relay);
    }

    #[test]
    fn candidates_exclude_srflx_when_udp_blocked() {
        let p = NetworkProfile::corporate_firewall();
        let cs = candidates_for(&p, "192.168.1.5", "stun.lited.io", "turn.lited.io");
        assert!(!cs.iter().any(|c| c.kind == CandidateKind::ServerReflexive));
        assert!(cs.iter().any(|c| c.kind == CandidateKind::Relay));
    }
}

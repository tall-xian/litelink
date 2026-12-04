//! 被控端模拟器（sessiond）。
//!
//! 无 UI、无网络：直接用 [`SessionFabric`] 驱动一次完整会话，
//! 打印事件轨迹、链路选路、画质自适应与统计汇总，
//! 用于在没有浏览器的情况下验证"采集 → 编码 → ICE 选路 → 画质自适应"整条链路。
//!
//! 运行：`cargo run -p lited-sessiond`

use lited_protocol::message::{ClientCommand, ServerEvent, SessionPhase, SimKind};
use lited_protocol::quality::{Plan, QualityMode};
use lited_signaling::demo::{DemoDevice, SessionFabric};

fn main() {
    let device = DemoDevice::new(Plan::Free);

    println!("==================================================");
    println!(" 轻联 LiteLink · 被控端模拟器 (sessiond)");
    println!("==================================================");
    println!(" 设备      {}", device.info.name);
    println!(" 系统      {}", device.info.os);
    println!(" 连接码    {}", device.code_grouped());
    println!(" 临时密码  {}", device.password_str());
    println!(" 套餐      {}", device.plan.label());
    println!("--------------------------------------------------");

    let mut fabric = SessionFabric::new(&device, QualityMode::Auto, 0);
    let code = device.code.compact();
    let password = device.password_str().to_string();
    let mut ts: u64 = 0;

    // 1. 连接
    println!("\n[连接] 使用连接码 {code} 发起连接");
    let mut frames = 0u64;
    emit(&fabric.connect(&code, &password, ts), &mut frames);

    // 2. 握手流程推进到会话中
    for _ in 0..60 {
        ts += 100;
        emit(&fabric.tick(ts), &mut frames);
        if fabric.engine().phase() == SessionPhase::Active {
            break;
        }
    }

    // 3. 稳定传输 3 秒
    let stable_until = ts + 3_000;
    while ts < stable_until {
        ts += 100;
        emit(&fabric.tick(ts), &mut frames);
    }
    let before = fabric.engine().effective_quality();
    println!(
        "\n[稳定] 首段推流完成：{} 帧 · 画质 {}",
        frames,
        before.profile.label()
    );

    // 4. 注入 30% 丢包，观察自适应降级
    println!("\n[弱网] 注入 30% 丢包，观察画质自适应");
    emit(
        &fabric.handle(ClientCommand::Simulate { kind: SimKind::PacketLoss, value: 0.30 }, ts),
        &mut frames,
    );
    for _ in 0..30 {
        ts += 500;
        emit(&fabric.tick(ts), &mut frames);
    }
    let after = fabric.engine().effective_quality();
    println!(
        "[弱网] 生效画质 {} → {}",
        shape(&before),
        shape(&after)
    );

    // 5. 强制走中继
    println!("\n[选路] 强制切换到中继链路");
    emit(
        &fabric.handle(ClientCommand::Simulate { kind: SimKind::ForceRelay, value: 1.0 }, ts),
        &mut frames,
    );
    for _ in 0..20 {
        ts += 100;
        emit(&fabric.tick(ts), &mut frames);
    }

    // 6. 断开并汇总
    println!("\n[断开] 主动结束会话");
    let ended = fabric.handle(ClientCommand::Disconnect, ts + 500);
    for ev in &ended {
        if let ServerEvent::Ended { reason, duration_ms, avg_rtt_ms, bytes, frames } = ev {
            println!("  结束原因  {reason}");
            println!("  会话时长  {:.1}s", *duration_ms as f64 / 1000.0);
            println!("  平均 RTT  {avg_rtt_ms:.0} ms");
            println!("  传输字节  {:.0} KB", *bytes as f64 / 1024.0);
            println!("  发送帧数  {frames}");
        }
    }
    println!("  累计帧数  {frames}");

    // 7. 审计链自校验
    match fabric.engine().audit().verify() {
        Ok(()) => println!("\n[审计] 哈希链自校验通过（{} 条事件）", fabric.engine().audit().events().len()),
        Err(e) => println!("\n[审计] 哈希链校验失败：{e}"),
    }

    println!("\n提示：运行 `cargo run -p lited-signaling` 后，用浏览器打开");
    println!("      http://127.0.0.1:8080 即可体验带界面的完整演示。");
}

/// 打印一批事件（帧只计数，不逐条打印）。
fn emit(events: &[ServerEvent], frames: &mut u64) {
    for ev in events {
        match ev {
            ServerEvent::Frame { .. } => *frames += 1,
            other => print_event(other),
        }
    }
}

fn print_event(ev: &ServerEvent) {
    match ev {
        ServerEvent::Hello { device, plan, .. } => {
            println!("  · 会话建立：{} · 套餐 {plan}", device.name);
        }
        ServerEvent::Phase { phase, at_ms, detail } => {
            println!("  [{:>4.1}s] 阶段 {:<10} {detail}", *at_ms as f64 / 1000.0, phase.label());
        }
        ServerEvent::Candidates { selected, .. } => {
            let reason = selected
                .relay_reason
                .as_deref()
                .map(|r| format!("（{r}）"))
                .unwrap_or_default();
            println!(
                "  · 选路 {}：{} → {} · RTT {}ms{reason}",
                selected.link.label(),
                selected.local,
                selected.remote,
                selected.rtt_ms
            );
        }
        ServerEvent::Quality { profile, width, height, fps, target_kbps, reason, .. } => {
            println!(
                "  · 画质 {width}×{height} @{fps}fps · {target_kbps}kbps · {} · {reason}",
                profile.label()
            );
        }
        ServerEvent::Stats(s) => {
            println!(
                "  · 统计 {} · RTT {}ms · 抖动 {}ms · 丢包 {:.1}% · {:.2} Mbps · 编码 {}ms",
                s.link.label(),
                s.rtt_ms,
                s.jitter_ms,
                s.loss_pct,
                s.mbps,
                s.encode_ms
            );
        }
        ServerEvent::Permission { key, value, .. } => {
            println!("  · 权限 {} → {}", key.label(), value.label());
        }
        ServerEvent::Notice { text, .. } => {
            println!("  ! {text}");
        }
        ServerEvent::Audit(a) => {
            println!("  · 审计 {}：{}", a.kind, a.detail);
        }
        ServerEvent::Ended { .. } => {}
        ServerEvent::Frame { .. } => {}
    }
}

fn shape(q: &lited_core::EffectiveQuality) -> String {
    format!("{}×{} @{}fps", q.width, q.height, q.fps)
}

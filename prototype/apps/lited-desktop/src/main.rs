//! 轻联 LiteLink 桌面客户端（Windows / macOS）。
//!
//! 形态参考 UU 远程 / RustDesk：一台设备同时具备
//! **被控端**（展示连接码与临时密码，供他人连接）与
//! **主控端**（输入连接码与密码发起连接）两个角色。
//!
//! 本阶段为"单机自连"演示：被控端就是本机，主控端连接本机连接码，
//! 画面来自**真实屏幕采集**（见 [`capture`]），完整跑通
//! 采集 → 编码 → ICE 选路 → 画质自适应 → 审计 的会话链路。
//! 复用 `lited-core::fabric::SessionFabric`，与信令服务共享同一套会话逻辑。
//!
//! 前端通过 Tauri IPC 调用命令（`host_info` / `send_command` /
//! `refresh_password`），并通过 `lited-session` / `lited-host` 事件接收
//! 会话事件流与设备信息更新。

#![cfg_attr(all(not(debug_assertions), target_os = "windows"), windows_subsystem = "windows")]

mod capture;

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use lited_core::fabric::{synthetic_factory, DemoDevice, SessionFabric};
use lited_protocol::ids::DeviceId;
use lited_protocol::message::{ClientCommand, DeviceInfo, ServerEvent};
use lited_protocol::quality::{Plan, QualityMode};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::capture::{MonitorHandle, MonitorInfo};

/// 会话事件流（承载 [`ServerEvent`]）。
const EVENT_SESSION: &str = "lited-session";
/// 本机（被控端）信息变更（临时密码刷新等）。
const EVENT_HOST: &str = "lited-host";

/// 交互指令：来自前端的调用，转发给会话线程。
enum UiMsg {
    /// 透传的会话指令（连接 / 画质 / 权限 / 网络模拟 / 断开 …）
    Command(ClientCommand),
    /// 轮换临时密码
    RefreshPassword,
}

/// 展示给前端的本机信息。
#[derive(Clone, Serialize)]
struct HostInfo {
    /// 9 位连接码（3-3-3 分组展示）
    code: String,
    /// 当前临时密码
    password: String,
    device: DeviceInfo,
    plan: String,
    /// 本机采集分辨率
    resolution: String,
    /// 采集后端说明（真实屏幕采集或降级合成桌面）
    capture_backend: String,
    /// 检测到的显示器
    monitors: Vec<MonitorInfo>,
    /// 平台权限提示（如 macOS 屏幕录制授权）
    permission_hint: Option<String>,
}

/// 应用共享状态。
struct AppState {
    tx: Sender<UiMsg>,
    host: Arc<Mutex<HostInfo>>,
}

// ---------------------------------------------------------------- IPC 命令

/// 读取本机（被控端）信息：连接码、临时密码、设备与采集后端。
#[tauri::command]
fn host_info(state: State<'_, AppState>) -> HostInfo {
    state.host.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// 透传一条会话指令给会话线程。
#[tauri::command]
fn send_command(cmd: ClientCommand, state: State<'_, AppState>) -> Result<(), String> {
    state.tx.send(UiMsg::Command(cmd)).map_err(|e| e.to_string())
}

/// 轮换临时密码；完成后经 `lited-host` 事件回推最新信息。
#[tauri::command]
fn refresh_password(state: State<'_, AppState>) -> Result<(), String> {
    state.tx.send(UiMsg::RefreshPassword).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------- 会话线程

/// 会话线程：独占 [`SessionFabric`]，按 ~60Hz 推进时间线并推送事件。
fn spawn_session(
    app: AppHandle,
    host: Arc<Mutex<HostInfo>>,
    mut device: DemoDevice,
    monitor: Option<MonitorHandle>,
    rx: Receiver<UiMsg>,
) {
    thread::spawn(move || {
        let start = Instant::now();
        let mut mode = QualityMode::Auto;
        let mut fabric: Option<SessionFabric> = None;

        loop {
            match rx.try_recv() {
                Ok(UiMsg::RefreshPassword) => {
                    let password = device.refresh_password();
                    if let Ok(mut h) = host.lock() {
                        h.password = password;
                        let _ = app.emit(EVENT_HOST, h.clone());
                    }
                    continue;
                }
                Ok(UiMsg::Command(cmd)) => {
                    let now = elapsed_ms(&start);
                    for ev in apply_command(&mut fabric, &device, &monitor, &mut mode, cmd, now) {
                        let _ = app.emit(EVENT_SESSION, ev);
                    }
                    continue;
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => break,
            }

            let now = elapsed_ms(&start);
            if let Some(f) = fabric.as_mut() {
                for ev in f.tick(now) {
                    let _ = app.emit(EVENT_SESSION, ev);
                }
            }
            thread::sleep(Duration::from_millis(16));
        }
    });
}

/// 把一条前端指令落到会话织物上。每次"连接"都新建一次会话，
/// 复用同一台设备身份与临时密码，行为与信令服务一致。
fn apply_command(
    fabric: &mut Option<SessionFabric>,
    device: &DemoDevice,
    monitor: &Option<MonitorHandle>,
    mode: &mut QualityMode,
    cmd: ClientCommand,
    now: u64,
) -> Vec<ServerEvent> {
    match cmd {
        ClientCommand::Connect { code, password } => {
            let factory = match monitor {
                Some(m) => capture::screen_factory(m.clone()),
                None => synthetic_factory(),
            };
            let mut session = SessionFabric::with_factory(device, *mode, now, factory);
            let events = session.connect(&code, &password, now);
            *fabric = Some(session);
            events
        }
        ClientCommand::SetQuality { mode: m } => {
            *mode = m;
            match fabric {
                Some(f) => f.handle(ClientCommand::SetQuality { mode: m }, now),
                None => Vec::new(),
            }
        }
        other => match fabric {
            Some(f) => f.handle(other, now),
            None => Vec::new(),
        },
    }
}

fn elapsed_ms(start: &Instant) -> u64 {
    start.elapsed().as_millis() as u64
}

// ---------------------------------------------------------------- 平台信息

fn host_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "LiteLink 设备".to_string())
}

fn os_label() -> String {
    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;
    let friendly = match os {
        "macos" => "macOS",
        "windows" => "Windows",
        "linux" => "Linux",
        other => other,
    };
    format!("{friendly} ({arch})")
}

/// 平台权限提示（技术文档 §6.2 异常：采集失败 / 权限缺失）。
fn permission_hint() -> Option<String> {
    if cfg!(target_os = "macos") {
        Some("首次使用请在「系统设置 → 隐私与安全性 → 屏幕录制」中授权本应用，否则画面为黑屏。".to_string())
    } else {
        None
    }
}

// ---------------------------------------------------------------- 入口

fn main() {
    tauri::Builder::default()
        .setup(|app| {
            let handle = app.handle().clone();

            // 1. 选择采集源：优先真实屏幕采集，失败则降级为合成桌面。
            let monitors = capture::list_monitors();
            let monitor_infos: Vec<MonitorInfo> = monitors.iter().map(capture::describe).collect();
            // 跨线程只传 `MonitorHandle`（Windows 上裸 `Monitor` 非 Send）。
            let primary = capture::pick_primary(&monitors).map(MonitorHandle);

            let (cap_w, cap_h, backend) = match monitor_infos
                .iter()
                .find(|m| m.is_primary)
                .or_else(|| monitor_infos.first())
            {
                Some(info) => (
                    info.width.max(1),
                    info.height.max(1),
                    format!("真实屏幕采集 · {}", info.name),
                ),
                None => (
                    1920,
                    1080,
                    "合成桌面（未检测到可用显示器，降级演示）".to_string(),
                ),
            };

            // 2. 设备身份与临时密码。
            let device = DemoDevice::with_info(
                DeviceInfo {
                    id: DeviceId::generate(),
                    name: host_name(),
                    os: os_label(),
                    version: format!("lited-desktop {}", env!("CARGO_PKG_VERSION")),
                    width: cap_w,
                    height: cap_h,
                    monitors: monitors.len().max(1) as u32,
                    online: true,
                    last_seen_ms: None,
                    group: Some("默认分组".to_string()),
                    tags: vec!["桌面端".to_string()],
                },
                Plan::Pro,
            );

            let host = Arc::new(Mutex::new(HostInfo {
                code: device.code_grouped(),
                password: device.password_str().to_string(),
                device: device.info.clone(),
                plan: device.plan.label().to_string(),
                resolution: format!("{cap_w}×{cap_h}"),
                capture_backend: backend,
                monitors: monitor_infos,
                permission_hint: permission_hint(),
            }));

            // 3. 启动会话线程并注册共享状态。
            let (tx, rx) = mpsc::channel();
            app.manage(AppState { tx, host: host.clone() });
            spawn_session(handle, host, device, primary, rx);

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![host_info, send_command, refresh_password])
        .run(tauri::generate_context!())
        .expect("启动 轻联 LiteLink 桌面客户端失败");
}

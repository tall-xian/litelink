//! 轻联 LiteLink 原型信令服务（可运行原型 · 控制端后端）。
//!
//! 一个进程同时承担三件事：
//! 1. 托管控制端前端（`prototype/web`）；
//! 2. 提供 REST 接口：健康检查、本机设备信息、设备列表、刷新临时密码；
//! 3. 通过 WebSocket 承载"被控端会话织物"（[`SessionFabric`]），把
//!    "采集 → 编码 → ICE 选路 → 画质自适应"产生的 [`ServerEvent`]
//!    实时推送给前端。
//!
//! 运行：`cargo run -p lited-signaling`（默认 http://127.0.0.1:8080）。

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::response::{IntoResponse, Json};
use axum::routing::{get, post};
use axum::Router;
use futures_util::{SinkExt, StreamExt};
use serde_json::json;
use tokio::sync::RwLock;
use tower_http::cors::CorsLayer;
use tower_http::services::{ServeDir, ServeFile};

use lited_protocol::message::{ClientCommand, NoticeLevel, ServerEvent};
use lited_protocol::quality::{Plan, QualityMode};
use lited_security::TempPassword;
use lited_signaling::demo::{DemoDevice, SessionFabric};

/// 共享状态：一台"本机"被控设备（连接码/临时密码可刷新）。
#[derive(Clone)]
struct AppState {
    device: Arc<RwLock<DemoDevice>>,
    boot_ms: u64,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info".into()),
        )
        .init();

    let device = DemoDevice::new(Plan::Free);
    let code = device.code_grouped();
    let password = device.password_str().to_string();
    let device_name = device.info.name.clone();

    let state = AppState {
        device: Arc::new(RwLock::new(device)),
        boot_ms: now_ms(),
    };

    // 前端静态资源目录：services/signaling/../../web → prototype/web
    let web_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web");
    let index = web_dir.join("index.html");
    let static_files = ServeDir::new(&web_dir).fallback(ServeFile::new(&index));

    let app = Router::new()
        .route("/api/health", get(health))
        .route("/api/info", get(info))
        .route("/api/devices", get(devices))
        .route("/api/password/refresh", post(refresh_password))
        .route("/ws", get(ws))
        .fallback_service(static_files)
        .layer(CorsLayer::permissive())
        .with_state(state);

    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(8080);
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let listener = tokio::net::TcpListener::bind(addr).await?;

    tracing::info!("轻联 LiteLink 原型信令服务已启动");
    tracing::info!("  控制台    http://{addr}");
    tracing::info!("  被控端    {device_name}");
    tracing::info!("  连接码    {code}");
    tracing::info!("  临时密码  {password}");

    axum::serve(listener, app).await?;
    Ok(())
}

// ---- REST ----

async fn health(State(st): State<AppState>) -> Json<serde_json::Value> {
    Json(json!({
        "status": "ok",
        "service": "lited-signaling",
        "version": env!("CARGO_PKG_VERSION"),
        "uptime_ms": now_ms().saturating_sub(st.boot_ms),
    }))
}

/// 本机被控设备信息 + 连接凭据（原型为单机自连演示，故直接下发）。
async fn info(State(st): State<AppState>) -> Json<serde_json::Value> {
    let d = st.device.read().await;
    Json(json!({
        "device": &d.info,
        "code": d.code_grouped(),
        "code_compact": d.code.compact(),
        "password": d.password_str(),
        "plan": d.plan,
        "plan_label": d.plan.label(),
    }))
}

/// 设备列表：本机 + 若干模拟远端设备，供"设备"页展示。
async fn devices(State(st): State<AppState>) -> Json<serde_json::Value> {
    let d = st.device.read().await;
    let mut list = vec![json!({
        "id": d.info.id,
        "name": d.info.name,
        "os": d.info.os,
        "online": true,
        "is_self": true,
        "group": d.info.group,
        "tags": d.info.tags,
        "code": d.code_grouped(),
    })];

    for (name, os, online, group, tags) in [
        ("设计部 · iMac 24", "macOS 14.6", true, "设计组", vec!["4K", "常用"]),
        ("办公机 · Windows 11", "Windows 11 23H2", true, "默认分组", vec!["财务"]),
        ("测试机 · Ubuntu 22.04", "Ubuntu 22.04 LTS", false, "研发组", vec!["CI", "无人值守"]),
    ] {
        list.push(json!({
            "id": lited_protocol::ids::DeviceId::generate(),
            "name": name,
            "os": os,
            "online": online,
            "is_self": false,
            "group": group,
            "tags": tags,
            "code": lited_protocol::ids::NineDigitCode::generate().grouped(),
        }));
    }

    Json(json!({ "devices": list }))
}

/// 刷新本机临时密码（产品文档 §4.1：临时密码可刷新）。
async fn refresh_password(State(st): State<AppState>) -> Json<serde_json::Value> {
    let mut d = st.device.write().await;
    d.password = TempPassword::generate();
    Json(json!({ "password": d.password_str() }))
}

// ---- WebSocket ----

async fn ws(ws: WebSocketUpgrade, State(st): State<AppState>) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, st))
}

async fn handle_socket(socket: WebSocket, st: AppState) {
    let (mut tx, mut rx) = socket.split();

    // 每条控制端连接独占一份会话织物（连接凭证来自共享的本机设备）。
    let device = st.device.read().await.clone();
    let mut fabric = SessionFabric::new(&device, QualityMode::Auto, now_ms());

    let mut ticker = tokio::time::interval(Duration::from_millis(100));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    loop {
        tokio::select! {
            _ = ticker.tick() => {
                let events = fabric.tick(now_ms());
                if !send_events(&mut tx, events).await {
                    break;
                }
            }
            incoming = rx.next() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        match serde_json::from_str::<ClientCommand>(&text) {
                            Ok(cmd) => {
                                let events = fabric.handle(cmd, now_ms());
                                if !send_events(&mut tx, events).await {
                                    break;
                                }
                            }
                            Err(e) => {
                                let ev = ServerEvent::Notice {
                                    level: NoticeLevel::Error,
                                    text: format!("指令解析失败：{e}"),
                                };
                                if !send_events(&mut tx, vec![ev]).await {
                                    break;
                                }
                            }
                        }
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Ok(_)) => {}
                    Some(Err(_)) => break,
                }
            }
        }
    }
}

/// 把一批事件按序写入 WebSocket 文本帧；返回 `false` 表示对端已断开。
async fn send_events<S>(tx: &mut S, events: Vec<ServerEvent>) -> bool
where
    S: futures_util::Sink<Message> + Unpin,
{
    for ev in events {
        let payload = match serde_json::to_string(&ev) {
            Ok(s) => s,
            Err(_) => continue,
        };
        if tx.send(Message::Text(payload)).await.is_err() {
            return false;
        }
    }
    true
}

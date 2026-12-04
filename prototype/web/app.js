/* 轻联 LiteLink · 控制台前端逻辑（V0.1 可运行原型） */

'use strict';

// ---------- 常量 ----------
const PHASES = [
  ['resolve', '解析地址'],
  ['confirm', '等待确认'],
  ['handshake', '安全握手'],
  ['punch', '建立链路'],
  ['first_frame', '等待首帧'],
  ['active', '会话中'],
];

// 与后端 PermissionKey::default_state() 保持一致
const PERMISSIONS = [
  ['input', '键鼠控制', 'allow'],
  ['clipboard', '剪贴板', 'allow'],
  ['file', '文件传输', 'allow'],
  ['audio', '系统音频', 'deny'],
  ['record', '会话录制', 'allow'],
  ['wake', '远程唤醒', 'deny'],
];

const VIEW_TITLES = {
  workbench: '工作台',
  devices: '设备',
  session: '会话',
  files: '文件',
  settings: '设置',
};

const PERM_CYCLE = ['allow', 'ask', 'deny'];
const PERM_LABEL = { allow: '允许', ask: '询问', deny: '禁止' };

// ---------- 状态 ----------
const state = {
  view: 'workbench',
  mode: 'auto',
  ws: null,
  sessionActive: false,
  phase: 'idle',
  link: 'direct',
  linkDetail: null,
  permissions: Object.fromEntries(PERMISSIONS.map(([k, , v]) => [k, v])),
  info: null,
  frameCount: 0,
};

// ---------- DOM ----------
const $ = (id) => document.getElementById(id);
const views = document.querySelectorAll('.view');
const navItems = document.querySelectorAll('.nav-item');
const toasts = $('toasts');
const stageCanvas = $('stageCanvas');
const frameImg = $('frameImg');
const stageCorner = $('stageCorner');
const stepper = $('stepper');
const statsPanel = $('statsPanel');
const permList = $('permList');
const linkDetail = $('linkDetail');

// ---------- 通用工具 ----------
function toast(level, text) {
  const el = document.createElement('div');
  el.className = 'toast ' + (level || '');
  el.textContent = text;
  toasts.appendChild(el);
  setTimeout(() => el.remove(), 4200);
}

function esc(s) {
  return String(s).replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
}

function setView(view) {
  state.view = view;
  navItems.forEach((n) => n.classList.toggle('active', n.dataset.view === view));
  views.forEach((v) => v.classList.toggle('active', v.id === 'view-' + view));
  $('viewTitle').textContent = VIEW_TITLES[view] || view;
}

function bindSegmented(container, onChange) {
  container.querySelectorAll('button').forEach((btn) => {
    btn.addEventListener('click', () => {
      container.querySelectorAll('button').forEach((b) => b.classList.remove('active'));
      btn.classList.add('active');
      onChange(btn.dataset.value);
    });
  });
}

function syncSegmented(group, value) {
  document.querySelectorAll(`.segmented[data-group="${group}"]`).forEach((seg) => {
    seg.querySelectorAll('button').forEach((b) => b.classList.toggle('active', b.dataset.value === value));
  });
}

// ---------- 导航 ----------
navItems.forEach((n) => n.addEventListener('click', () => setView(n.dataset.view)));
document.querySelectorAll('.segmented').forEach((seg) => {
  bindSegmented(seg, (value) => {
    const group = seg.dataset.group;
    if (group === 'quality') {
      state.mode = value;
      syncSegmented('quality', value);
      syncSegmented('quality-session', value);
      if (state.ws && state.ws.readyState === WebSocket.OPEN && state.sessionActive) {
        send({ type: 'set_quality', mode: value });
      }
    } else if (group === 'quality-session') {
      state.mode = value;
      syncSegmented('quality', value);
      syncSegmented('quality-session', value);
      if (state.ws && state.ws.readyState === WebSocket.OPEN && state.sessionActive) {
        send({ type: 'set_quality', mode: value });
      }
    } else if (group === 'quality-default') {
      syncSegmented('quality-default', value);
      toast('info', '默认画质已设为「' + (value === 'auto' ? '自动' : value === 'clear' ? '清晰' : '流畅') + '」');
    }
  });
});

// ---------- REST ----------
async function loadInfo() {
  const res = await fetch('/api/info');
  const data = await res.json();
  state.info = data;
  $('selfCode').textContent = data.code;
  $('selfPassword').textContent = data.password;
  $('selfMeta').innerHTML = [
    `<span class="chip">${esc(data.device.name)}</span>`,
    `<span class="chip">${esc(data.device.os)}</span>`,
    `<span class="chip">${esc(data.plan_label)}</span>`,
    `<span class="chip">${data.device.width}×${data.device.height}</span>`,
    `<button class="btn ghost" id="btnFill" style="padding:4px 10px;font-size:12px">填入</button>`,
  ].join('');
  const fill = $('btnFill');
  if (fill) fill.addEventListener('click', () => {
    $('inputCode').value = data.code;
    $('inputPassword').value = data.password;
    toast('info', '已填入本机连接码与临时密码');
  });
}

async function loadDevices() {
  const grid = $('deviceGrid');
  grid.innerHTML = '<div class="muted">加载中…</div>';
  const res = await fetch('/api/devices');
  const { devices } = await res.json();
  grid.innerHTML = devices
    .map(
      (d) => `
    <div class="device-card">
      <div class="dev-top">
        <div>
          <div class="dev-name">${esc(d.name)} ${d.is_self ? '<span class="self-tag">本机</span>' : ''}</div>
          <div class="dev-os">${esc(d.os)}</div>
        </div>
        <div class="status-dot ${d.online ? 'on' : 'off'}" title="${d.online ? '在线' : '离线'}"></div>
      </div>
      <div class="dev-code">连接码 <b>${esc(d.code)}</b></div>
      <div class="dev-tags">
        ${(d.tags || []).map((t) => `<span class="chip">${esc(t)}</span>`).join('')}
        ${d.group ? `<span class="chip">${esc(d.group)}</span>` : ''}
      </div>
      <div class="row" style="margin-top:14px">
        <button class="btn ghost" data-fill="${esc(d.code)}">填入连接码</button>
      </div>
    </div>`
    )
    .join('');
  grid.querySelectorAll('[data-fill]').forEach((b) =>
    b.addEventListener('click', () => {
      $('inputCode').value = b.dataset.fill;
      $('inputPassword').value = '';
      setView('workbench');
      $('inputPassword').focus();
      toast('info', '已填入连接码，请输入该设备密码');
    })
  );
}

async function loadHealth() {
  const res = await fetch('/api/health');
  const h = await res.json();
  $('serviceInfo').innerHTML = `
    <div><span class="k">服务</span><span class="v">${esc(h.service)}</span></div>
    <div><span class="k">版本</span><span class="v">${esc(h.version)}</span></div>
    <div><span class="k">已运行</span><span class="v">${Math.round(h.uptime_ms / 1000)}s</span></div>
    <div><span class="k">WebSocket</span><span class="v">ws://${location.host}/ws</span></div>`;
}

$('btnRefreshPw').addEventListener('click', async () => {
  const res = await fetch('/api/password/refresh', { method: 'POST' });
  const { password } = await res.json();
  $('selfPassword').textContent = password;
  toast('info', '临时密码已刷新');
});
$('btnReloadDevices').addEventListener('click', loadDevices);
$('btnRefreshPw').addEventListener('click', loadInfo);

// ---------- 连接码输入自动 3-3-3 分组 ----------
$('inputCode').addEventListener('input', (e) => {
  const digits = e.target.value.replace(/\D/g, '').slice(0, 9);
  const parts = digits.match(/.{1,3}/g) || [];
  e.target.value = parts.join(' ');
});

// ---------- WebSocket 会话 ----------
function send(obj) {
  if (state.ws && state.ws.readyState === WebSocket.OPEN) {
    state.ws.send(JSON.stringify(obj));
  }
}

$('btnConnect').addEventListener('click', () => {
  const code = $('inputCode').value.replace(/\s/g, '');
  const password = $('inputPassword').value.trim();
  if (code.length !== 9) return toast('error', '请输入 9 位连接码');
  if (!password) return toast('error', '请输入密码');

  if (state.ws) { try { state.ws.close(); } catch (_) {} }
  setView('session');
  resetSession();

  const proto = location.protocol === 'https:' ? 'wss' : 'ws';
  const ws = new WebSocket(`${proto}://${location.host}/ws`);
  state.ws = ws;

  ws.onopen = () => {
    send({ type: 'connect', code, password });
  };
  ws.onmessage = (e) => {
    let ev;
    try { ev = JSON.parse(e.data); } catch (_) { return; }
    handleEvent(ev);
  };
  ws.onerror = () => toast('error', '与信令服务的连接异常');
  ws.onclose = () => {
    setConnState(false, '未连接');
    $('navLiveDot').hidden = true;
    state.sessionActive = false;
  };
});

function resetSession() {
  state.sessionActive = false;
  state.phase = 'idle';
  state.frameCount = 0;
  stageCanvas.classList.remove('has-frame');
  stageCorner.hidden = true;
  renderStepper('idle');
  statsPanel.innerHTML = '<div class="muted">等待会话建立…</div>';
  linkDetail.innerHTML = '<span class="muted">—</span>';
  $('qualityBadge').textContent = '—';
  $('qualityReason').textContent = '—';
  renderPerms();
  renderFilesGate();
}

function handleEvent(ev) {
  switch (ev.type) {
    case 'hello':
      state.sessionActive = true;
      setConnState(true, '已连接 · ' + ev.device.name);
      $('navLiveDot').hidden = false;
      $('connectHint').textContent = `会话 ${String(ev.session_id).slice(0, 8)}… 已建立 · 套餐 ${ev.plan}`;
      if (state.mode !== 'auto') send({ type: 'set_quality', mode: state.mode });
      renderPerms();
      break;
    case 'phase':
      state.phase = ev.phase;
      renderStepper(ev.phase);
      if (ev.phase === 'active') {
        state.sessionActive = true;
        toast('info', '会话已建立');
      }
      if (ev.phase === 'ended' || ev.phase === 'failed') {
        state.sessionActive = false;
        $('navLiveDot').hidden = true;
        setConnState(false, ev.phase === 'failed' ? '连接失败' : '会话已结束');
        renderFilesGate();
      }
      if (ev.phase === 'reconnecting') toast('warn', '链路中断，正在重连…');
      break;
    case 'candidates':
      state.link = ev.selected.link;
      state.linkDetail = ev.selected;
      renderLink(ev.selected);
      break;
    case 'frame':
      renderFrame(ev);
      break;
    case 'stats':
      renderStats(ev);
      break;
    case 'quality':
      syncSegmented('quality', ev.mode);
      syncSegmented('quality-session', ev.mode);
      state.mode = ev.mode;
      $('qualityBadge').textContent = `${ev.width}×${ev.height} @${ev.fps}`;
      $('qualityReason').textContent = ev.reason;
      break;
    case 'permission':
      state.permissions[ev.key] = ev.value;
      renderPerms();
      break;
    case 'notice':
      toast(ev.level === 'error' ? 'error' : ev.level === 'warn' ? 'warn' : 'info', ev.text);
      break;
    case 'ended':
      toast('info', `会话结束：${ev.reason} · 时长 ${(ev.duration_ms / 1000).toFixed(1)}s · ${ev.frames} 帧`);
      state.sessionActive = false;
      break;
    case 'audit':
      break;
  }
}

let framePending = null;
let frameDecoding = false;
frameImg.addEventListener('load', () => {
  frameDecoding = false;
  if (framePending) { const d = framePending; framePending = null; renderFrame(d); }
});
frameImg.addEventListener('error', () => { frameDecoding = false; });

function renderFrame(ev) {
  state.frameCount++;
  if (frameDecoding) { framePending = ev; return; }
  frameDecoding = true;
  frameImg.src = 'data:image/jpeg;base64,' + ev.data;
  stageCanvas.classList.add('has-frame');
  stageCorner.hidden = false;
  stageCorner.textContent = `${ev.width}×${ev.height} · ${ev.codec.toUpperCase()} · #${ev.seq}`;
}

function renderStats(s) {
  const lossCls = s.loss_pct > 3 ? 'warn' : '';
  const rttCls = s.rtt_ms > 150 ? 'warn' : s.rtt_ms < 60 ? 'good' : '';
  statsPanel.innerHTML = `
    <div class="stat"><div class="k">实时帧率</div><div class="v">${s.fps} fps</div></div>
    <div class="stat"><div class="k">码率</div><div class="v">${s.mbps.toFixed(2)} Mbps</div></div>
    <div class="stat"><div class="k">往返时延</div><div class="v ${rttCls}">${s.rtt_ms} ms</div></div>
    <div class="stat"><div class="k">抖动</div><div class="v">${s.jitter_ms} ms</div></div>
    <div class="stat"><div class="k">丢包</div><div class="v ${lossCls}">${s.loss_pct.toFixed(1)}%</div></div>
    <div class="stat"><div class="k">编码耗时</div><div class="v">${s.encode_ms.toFixed(1)} ms</div></div>
    <div class="stat"><div class="k">累计流量</div><div class="v">${(s.bytes / 1048576).toFixed(2)} MB</div></div>
    <div class="stat"><div class="k">接收帧</div><div class="v">${state.frameCount}</div></div>`;
}

function renderLink(sel) {
  const badge = $('linkBadge');
  badge.textContent = sel.link === 'direct' ? '直连' : '中继';
  badge.className = 'badge link-badge ' + (sel.link === 'direct' ? 'direct' : 'relay');
  const reason = sel.relay_reason ? `<div><span class="k">原因</span><span class="v">${esc(sel.relay_reason)}</span></div>` : '';
  linkDetail.innerHTML = `
    <div><span class="k">本端</span><span class="v">${esc(sel.local)}</span></div>
    <div><span class="k">对端</span><span class="v">${esc(sel.remote)}</span></div>
    <div><span class="k">链路 RTT</span><span class="v">${sel.rtt_ms} ms</span></div>${reason}`;
}

function renderStepper(phase) {
  const idx = PHASES.findIndex((p) => p[0] === phase);
  stepper.innerHTML = PHASES.map((p, i) => {
    let cls = 'step';
    if (phase === 'failed') cls += ' error';
    else if (phase === 'ended') cls += ' done';
    else if (idx >= 0) cls += i < idx ? ' done' : i === idx ? ' active' : '';
    return `<div class="${cls}">${p[1]}</div>`;
  }).join('');
}

function renderPerms() {
  permList.innerHTML = PERMISSIONS.map(([key, label]) => {
    const v = state.permissions[key] || 'deny';
    const editable = state.sessionActive;
    return `<div class="perm-row">
      <span>${label}</span>
      <button class="perm-btn ${v}" data-key="${key}" ${editable ? '' : 'disabled'}>${PERM_LABEL[v]}</button>
    </div>`;
  }).join('');
  permList.querySelectorAll('.perm-btn').forEach((b) =>
    b.addEventListener('click', () => {
      const key = b.dataset.key;
      const cur = state.permissions[key];
      const next = PERM_CYCLE[(PERM_CYCLE.indexOf(cur) + 1) % PERM_CYCLE.length];
      state.permissions[key] = next;
      renderPerms();
      send({ type: 'set_permission', key, value: next });
      toast('info', `${PERMISSIONS.find((p) => p[0] === key)[1]} → ${PERM_LABEL[next]}`);
    })
  );
  renderFilesGate();
}

function renderFilesGate() {
  const gate = $('filesGate');
  if (!gate) return;
  const sessionOn = state.sessionActive || state.phase === 'active';
  const fileAllowed = state.permissions.file === 'allow';
  if (sessionOn && fileAllowed) {
    gate.className = 'perm-gate ok';
    gate.textContent = '文件传输已授权，可拖拽文件发送（原型占位）';
  } else if (sessionOn && !fileAllowed) {
    gate.className = 'perm-gate';
    gate.textContent = '「文件传输」权限当前为「' + PERM_LABEL[state.permissions.file] + '」，请在会话页调整';
  } else {
    gate.className = 'perm-gate';
    gate.textContent = '未连接会话';
  }
}

function setConnState(on, text) {
  const el = $('connState');
  el.classList.toggle('on', on);
  $('connStateText').textContent = text;
}

// ---------- 会话工具栏 ----------
$('btnDisconnect').addEventListener('click', () => {
  send({ type: 'disconnect' });
  toast('warn', '已发送断开请求');
});
$('btnReconnect').addEventListener('click', () => {
  send({ type: 'reconnect' });
  toast('warn', '正在重新协商链路…');
});

// ---------- 网络模拟 ----------
$('simLoss').addEventListener('input', (e) => {
  const pct = +e.target.value;
  $('lossVal').textContent = pct + '%';
  send({ type: 'simulate', kind: 'packet_loss', value: pct / 100 });
});
$('simLatency').addEventListener('input', (e) => {
  const ms = +e.target.value;
  $('latVal').textContent = ms + 'ms';
  send({ type: 'simulate', kind: 'latency', value: ms });
});
$('simRelay').addEventListener('change', (e) => {
  send({ type: 'simulate', kind: 'force_relay', value: e.target.checked ? 1 : 0 });
});
$('btnSimReset').addEventListener('click', () => {
  $('simLoss').value = 0; $('lossVal').textContent = '0%';
  $('simLatency').value = 0; $('latVal').textContent = '0ms';
  $('simRelay').checked = false;
  send({ type: 'simulate', kind: 'reset', value: 0 });
  toast('info', '已恢复默认网络条件');
});

// ---------- 文件拖拽（占位） ----------
const dropzone = $('dropzone');
['dragenter', 'dragover'].forEach((t) =>
  dropzone.addEventListener(t, (e) => { e.preventDefault(); dropzone.classList.add('armed'); })
);
['dragleave', 'drop'].forEach((t) =>
  dropzone.addEventListener(t, (e) => { e.preventDefault(); dropzone.classList.remove('armed'); })
);
dropzone.addEventListener('drop', (e) => {
  const files = [...(e.dataTransfer?.files || [])];
  if (!files.length) return;
  if (!(state.sessionActive && state.permissions.file === 'allow')) {
    return toast('error', '未连接会话或文件传输未授权');
  }
  const list = $('fileList');
  files.forEach((f) => {
    const li = document.createElement('li');
    li.innerHTML = `<span>${esc(f.name)}</span><span class="muted">${(f.size / 1024).toFixed(1)} KB · 原型占位</span>`;
    list.appendChild(li);
  });
  toast('info', `已接收 ${files.length} 个文件（原型占位，不实际传输）`);
});

// ---------- 启动 ----------
renderStepper('idle');
renderPerms();
loadInfo();
loadDevices();
loadHealth();
setView('workbench');

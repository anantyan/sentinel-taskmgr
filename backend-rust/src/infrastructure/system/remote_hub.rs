use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::{broadcast, mpsc, oneshot, Mutex};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message as WsClientMsg;
use uuid::Uuid;

use crate::application::ports::node_port::NodePort;
use crate::domain::entities::pc_profile::{ConnectionMode, TestConnectionResponse};
use crate::domain::repositories::BoxFuture;
use crate::domain::entities::system::HostOverview;
use crate::domain::entities::telemetry::{
    PerfHistoryPoint, TelemetryFrame, TelemetrySnapshotPayload, TerminateProcessRequest,
};
use crate::domain::entities::watchdog::{
    PanicReliefActionItem, PanicReliefMode, PanicReliefRequest, PanicReliefResult,
};
use crate::domain::entities::win32_control::{
    ServiceControlRequest, SetAffinityRequest, SetEfficiencyRequest, SetPriorityRequest,
    SuspendResumeRequest, ToggleStartupRequest,
};
use crate::domain::errors::DomainError;
use crate::domain::policies::hard_whitelist::is_hard_protected_process;
use crate::infrastructure::system::local_probe;
use crate::infrastructure::system::telemetry_hub::TelemetryHub;
use crate::infrastructure::system::watchdog_engine::select_top_offenders;
use crate::infrastructure::system::win32_controls::{self, ControlStateTracker};
use crate::infrastructure::system::win32_perf;

const REMOTE_HISTORY_CAPACITY: usize = 60;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteCommandEnvelope {
    pub req_id: String,
    pub action: String,
    pub payload: Value,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AgentInboundMessage {
    AgentHello {
        hostname: Option<String>,
        os_label: Option<String>,
        cpu_label: Option<String>,
        snapshot: TelemetryFrame,
    },
    AgentTick {
        snapshot: TelemetryFrame,
    },
    AgentCommandResult {
        req_id: String,
        ok: bool,
        payload: Option<Value>,
        error: Option<String>,
    },
}

struct ConnectedReverseNode {
    conn_id: String,
    latest_snapshot: RwLock<TelemetryFrame>,
    history: RwLock<VecDeque<PerfHistoryPoint>>,
    tx: broadcast::Sender<Arc<TelemetryFrame>>,
    cmd_tx: mpsc::Sender<RemoteCommandEnvelope>,
    pending: Mutex<HashMap<String, oneshot::Sender<Result<Value, String>>>>,
}

pub struct ReverseNodeGuard {
    pc_id: String,
    conn_id: String,
    hub: RemoteNodeHub,
}

impl Drop for ReverseNodeGuard {
    fn drop(&mut self) {
        let Ok(mut nodes) = self.hub.reverse_nodes.write() else {
            return;
        };
        let should_remove = nodes
            .get(&self.pc_id)
            .is_some_and(|node| node.conn_id == self.conn_id);
        if should_remove {
            nodes.remove(&self.pc_id);
        }
    }
}

#[derive(Clone)]
pub struct RemoteNodeHub {
    reverse_nodes: Arc<RwLock<HashMap<String, Arc<ConnectedReverseNode>>>>,
    http: reqwest::Client,
}

impl Default for RemoteNodeHub {
    fn default() -> Self {
        Self::new()
    }
}

impl RemoteNodeHub {
    pub fn new() -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(6))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            reverse_nodes: Arc::new(RwLock::new(HashMap::new())),
            http,
        }
    }

    pub fn register_reverse_node(
        &self,
        pc_id: String,
        mut initial_frame: TelemetryFrame,
        cmd_tx: mpsc::Sender<RemoteCommandEnvelope>,
    ) -> ReverseNodeGuard {
        initial_frame.pc_id = pc_id.clone();
        let conn_id = Uuid::now_v7().to_string();
        let (tx, _) = broadcast::channel(32);

        let mut history = VecDeque::with_capacity(REMOTE_HISTORY_CAPACITY);
        history.push_back(history_point_from_frame(&initial_frame));

        let node = Arc::new(ConnectedReverseNode {
            conn_id: conn_id.clone(),
            latest_snapshot: RwLock::new(initial_frame),
            history: RwLock::new(history),
            tx,
            cmd_tx,
            pending: Mutex::new(HashMap::new()),
        });

        if let Ok(mut guard) = self.reverse_nodes.write() {
            guard.insert(pc_id.clone(), node);
        }

        ReverseNodeGuard {
            pc_id,
            conn_id,
            hub: self.clone(),
        }
    }

    pub fn push_reverse_frame(&self, pc_id: &str, mut frame: TelemetryFrame) {
        frame.pc_id = pc_id.to_owned();
        let node = {
            let Ok(nodes) = self.reverse_nodes.read() else {
                return;
            };
            nodes.get(pc_id).cloned()
        };
        let Some(node) = node else {
            return;
        };

        let pt = history_point_from_frame(&frame);
        if let Ok(mut snap_lock) = node.latest_snapshot.write() {
            *snap_lock = frame.clone();
        }
        if let Ok(mut hist_lock) = node.history.write() {
            if hist_lock.len() >= REMOTE_HISTORY_CAPACITY {
                hist_lock.pop_front();
            }
            hist_lock.push_back(pt);
        }
        let _ = node.tx.send(Arc::new(frame));
    }

    pub async fn complete_command_response(
        &self,
        pc_id: &str,
        req_id: &str,
        ok: bool,
        payload: Option<Value>,
        error: Option<String>,
    ) {
        let node = {
            let Ok(nodes) = self.reverse_nodes.read() else {
                return;
            };
            nodes.get(pc_id).cloned()
        };
        let Some(node) = node else {
            return;
        };

        let tx_opt = {
            let mut pending = node.pending.lock().await;
            pending.remove(req_id)
        };
        if let Some(tx) = tx_opt {
            let res = if ok {
                Ok(payload.unwrap_or_else(|| json!({ "ok": true })))
            } else {
                Err(error.unwrap_or_else(|| "Remote reverse agent execution failed".into()))
            };
            let _ = tx.send(res);
        }
    }

    pub fn is_reverse_online(&self, pc_id: &str) -> bool {
        self.reverse_nodes
            .read()
            .map(|nodes| nodes.contains_key(pc_id))
            .unwrap_or(false)
    }

    pub fn get_reverse_snapshot(&self, pc_id: &str) -> Option<TelemetrySnapshotPayload> {
        let node = {
            let nodes = self.reverse_nodes.read().ok()?;
            nodes.get(pc_id)?.clone()
        };
        let snapshot = node.latest_snapshot.read().ok()?.clone();
        let history = node.history.read().ok()?.iter().cloned().collect();
        Some(TelemetrySnapshotPayload { snapshot, history })
    }

    pub fn subscribe_reverse(
        &self,
        pc_id: &str,
    ) -> Option<broadcast::Receiver<Arc<TelemetryFrame>>> {
        let nodes = self.reverse_nodes.read().ok()?;
        nodes.get(pc_id).map(|n| n.tx.subscribe())
    }

    pub async fn send_reverse_command(
        &self,
        pc_id: &str,
        action: &str,
        payload: Value,
    ) -> Result<Value, DomainError> {
        let node = {
            let Ok(nodes) = self.reverse_nodes.read() else {
                return Err(DomainError::Internal("Remote hub lock poisoned".into()));
            };
            nodes.get(pc_id).cloned()
        }
        .ok_or_else(|| {
            DomainError::Validation(format!(
                "Remote Reverse Agent '{pc_id}' sedang offline atau belum terhubung"
            ))
        })?;

        let req_id = Uuid::now_v7().to_string();
        let (tx, rx) = oneshot::channel();
        {
            let mut pending = node.pending.lock().await;
            pending.insert(req_id.clone(), tx);
        }

        let env = RemoteCommandEnvelope {
            req_id: req_id.clone(),
            action: action.to_owned(),
            payload,
        };
        if node.cmd_tx.send(env).await.is_err() {
            let mut pending = node.pending.lock().await;
            pending.remove(&req_id);
            return Err(DomainError::Validation(format!(
                "Koneksi Reverse Agent '{pc_id}' terputus"
            )));
        }

        match tokio::time::timeout(Duration::from_secs(7), rx).await {
            Ok(Ok(Ok(val))) => Ok(val),
            Ok(Ok(Err(msg))) => Err(DomainError::Validation(msg)),
            Ok(Err(_)) => Err(DomainError::Internal(
                "Reverse agent dropped response".into(),
            )),
            Err(_) => {
                let mut pending = node.pending.lock().await;
                pending.remove(&req_id);
                Err(DomainError::Internal(
                    "Timeout menunggu eksekusi perintah dari Reverse Agent".into(),
                ))
            }
        }
    }

    pub async fn test_direct_endpoint(
        &self,
        endpoint_url: &str,
        bearer_token: Option<&str>,
    ) -> TestConnectionResponse {
        let base = endpoint_url.trim_end_matches('/');
        let start = Instant::now();
        let readiness_url = format!("{base}/api/v1/health/readiness");

        match self.http.get(&readiness_url).send().await {
            Ok(resp) if resp.status().is_success() => {
                let latency_ms = start.elapsed().as_millis() as u64;
                if let Some(tok) = bearer_token.filter(|t| !t.trim().is_empty()) {
                    let ov_url = format!("{base}/api/v1/system/overview");
                    if let Ok(ov_resp) = self.http.get(&ov_url).bearer_auth(tok.trim()).send().await
                    {
                        if ov_resp.status().is_success() {
                            if let Ok(ov) = ov_resp.json::<HostOverview>().await {
                                return TestConnectionResponse {
                                    ok: true,
                                    mode: ConnectionMode::Direct,
                                    latency_ms: start.elapsed().as_millis() as u64,
                                    message: format!(
                                        "Terhubung penuh ke {} ({})",
                                        ov.hostname, ov.os_name
                                    ),
                                    remote_hostname: Some(ov.hostname),
                                    os_label: Some(format!("{} {}", ov.os_name, ov.os_version)),
                                    cpu_label: Some(ov.cpu_brand),
                                };
                            }
                        }
                    }
                }
                TestConnectionResponse {
                    ok: true,
                    mode: ConnectionMode::Direct,
                    latency_ms,
                    message: "Endpoint remote Sentinel dapat dijangkau".into(),
                    remote_hostname: None,
                    os_label: None,
                    cpu_label: None,
                }
            }
            Ok(resp) => TestConnectionResponse {
                ok: false,
                mode: ConnectionMode::Direct,
                latency_ms: start.elapsed().as_millis() as u64,
                message: format!("Remote host merespons HTTP {}", resp.status()),
                remote_hostname: None,
                os_label: None,
                cpu_label: None,
            },
            Err(err) => TestConnectionResponse {
                ok: false,
                mode: ConnectionMode::Direct,
                latency_ms: start.elapsed().as_millis() as u64,
                message: format!("Gagal menjangkau endpoint: {err}"),
                remote_hostname: None,
                os_label: None,
                cpu_label: None,
            },
        }
    }

    pub async fn fetch_direct_snapshot(
        &self,
        pc_id: &str,
        endpoint_url: &str,
        bearer_token: Option<&str>,
    ) -> Result<TelemetrySnapshotPayload, DomainError> {
        let base = endpoint_url.trim_end_matches('/');
        let url = format!("{base}/api/v1/telemetry/snapshot");
        let mut req = self.http.get(&url);
        if let Some(tok) = bearer_token.filter(|t| !t.trim().is_empty()) {
            req = req.bearer_auth(tok.trim());
        }

        let resp = req
            .send()
            .await
            .map_err(|e| DomainError::Internal(format!("Direct Pull gagal: {e}")))?;

        if !resp.status().is_success() {
            return Err(DomainError::Unauthorized(format!(
                "Remote node menolak request snapshot (HTTP {})",
                resp.status()
            )));
        }

        let mut payload: TelemetrySnapshotPayload = resp
            .json()
            .await
            .map_err(|e| DomainError::Internal(format!("Invalid remote snapshot JSON: {e}")))?;
        payload.snapshot.pc_id = pc_id.to_owned();
        Ok(payload)
    }

    pub async fn proxy_direct_get(
        &self,
        endpoint_url: &str,
        path: &str,
        bearer_token: Option<&str>,
    ) -> Result<Value, DomainError> {
        let base = endpoint_url.trim_end_matches('/');
        let url = format!("{base}{path}");
        let mut req = self.http.get(&url);
        if let Some(tok) = bearer_token.filter(|t| !t.trim().is_empty()) {
            req = req.bearer_auth(tok.trim());
        }

        let resp = req
            .send()
            .await
            .map_err(|e| DomainError::Internal(format!("Direct GET gagal: {e}")))?;
        let status = resp.status();
        let val: Value = resp
            .json()
            .await
            .unwrap_or_else(|_| json!({ "status": status.as_u16() }));

        if !status.is_success() {
            let msg = val["message"]
                .as_str()
                .unwrap_or("Remote node rejected query")
                .to_owned();
            return Err(if status.as_u16() == 401 {
                DomainError::Unauthorized(msg)
            } else if status.as_u16() == 403 {
                DomainError::Forbidden(msg)
            } else {
                DomainError::Validation(msg)
            });
        }
        Ok(val)
    }

    pub async fn proxy_direct_post(
        &self,
        endpoint_url: &str,
        path: &str,
        bearer_token: Option<&str>,
        action_token: Option<&str>,
        body: Option<Value>,
    ) -> Result<Value, DomainError> {
        let base = endpoint_url.trim_end_matches('/');
        let url = format!("{base}{path}");
        let mut req = self.http.post(&url);
        if let Some(tok) = bearer_token.filter(|t| !t.trim().is_empty()) {
            req = req.bearer_auth(tok.trim());
        }
        if let Some(act) = action_token.filter(|t| !t.trim().is_empty()) {
            req = req.header("x-action-token", act.trim());
        }
        if let Some(b) = body {
            req = req.json(&b);
        }

        let resp = req
            .send()
            .await
            .map_err(|e| DomainError::Internal(format!("Direct Proxy gagal: {e}")))?;

        let status = resp.status();
        let val: Value = resp
            .json()
            .await
            .unwrap_or_else(|_| json!({ "status": status.as_u16() }));

        if !status.is_success() {
            let msg = val["message"]
                .as_str()
                .unwrap_or("Remote node rejected control action")
                .to_owned();
            return Err(if status.as_u16() == 403 {
                DomainError::Forbidden(msg)
            } else if status.as_u16() == 401 {
                DomainError::Unauthorized(msg)
            } else {
                DomainError::Validation(msg)
            });
        }

        Ok(val)
    }
}

impl NodePort for RemoteNodeHub {
    fn is_reverse_online(&self, pc_id: &str) -> bool {
        RemoteNodeHub::is_reverse_online(self, pc_id)
    }

    fn get_reverse_cpu_label(&self, pc_id: &str) -> Option<String> {
        self.get_reverse_snapshot(pc_id)
            .map(|s| s.snapshot.cpu.brand)
    }

    fn test_direct_endpoint<'a>(
        &'a self,
        endpoint_url: &'a str,
        bearer_token: Option<&'a str>,
    ) -> BoxFuture<'a, TestConnectionResponse> {
        Box::pin(async move {
            RemoteNodeHub::test_direct_endpoint(self, endpoint_url, bearer_token).await
        })
    }

    fn test_local_host(&self) -> BoxFuture<'_, Result<TestConnectionResponse, DomainError>> {
        Box::pin(async move {
            let ov = tokio::task::spawn_blocking(local_probe::collect_host_overview)
                .await
                .map_err(|e| DomainError::Internal(format!("Host probe panicked: {e}")))?;
            Ok(TestConnectionResponse {
                ok: true,
                mode: ConnectionMode::Local,
                latency_ms: 0,
                message: format!(
                    "Host lokal '{}' aktif ({} core)",
                    ov.hostname, ov.logical_processors
                ),
                remote_hostname: Some(ov.hostname),
                os_label: Some(format!("{} {}", ov.os_name, ov.os_version)),
                cpu_label: Some(ov.cpu_brand),
            })
        })
    }
}

pub fn history_point_from_frame(frame: &TelemetryFrame) -> PerfHistoryPoint {
    let disk_active_pct = frame
        .disks
        .iter()
        .map(|d| d.active_time_pct)
        .fold(0.0_f32, f32::max);
    let disk_read_bps = frame.disks.iter().map(|d| d.read_bytes_per_sec).sum();
    let disk_write_bps = frame.disks.iter().map(|d| d.write_bytes_per_sec).sum();
    let mut net_rx_bps = 0u64;
    let mut net_tx_bps = 0u64;
    let mut per_network = std::collections::HashMap::with_capacity(frame.networks.len());
    for net in &frame.networks {
        net_rx_bps = net_rx_bps.saturating_add(net.rx_bytes_per_sec);
        net_tx_bps = net_tx_bps.saturating_add(net.tx_bytes_per_sec);
        per_network.insert(
            net.name.clone(),
            crate::domain::entities::telemetry::NetworkHistorySample {
                rx_bps: net.rx_bytes_per_sec,
                tx_bps: net.tx_bytes_per_sec,
            },
        );
    }

    PerfHistoryPoint {
        timestamp_ms: frame.timestamp_ms,
        cpu_total: frame.cpu.total_usage_pct,
        per_core: frame.cpu.per_core_usage_pct.clone(),
        memory_pct: frame.memory.usage_pct,
        disk_active_pct,
        disk_read_bps,
        disk_write_bps,
        net_rx_bps,
        net_tx_bps,
        gpu_pct: frame.gpu.utilization_pct,
        per_network,
    }
}

pub fn normalize_ws_agent_url(raw_hub_url: &str, token: &str) -> String {
    let trimmed = raw_hub_url.trim();
    let sep = if trimmed.contains('?') { '&' } else { '?' };
    format!("{trimmed}{sep}token={token}")
}

/// Outbound Reverse WebSocket Agent loop (`--agent-connect`), running cleanly on secondary PCs behind NAT.
pub async fn run_reverse_agent_loop(
    hub_ws_url: String,
    agent_token: String,
    agent_name: Option<String>,
    shutdown: Arc<AtomicBool>,
) -> Result<(), Box<dyn std::error::Error>> {
    let overview = tokio::task::spawn_blocking(local_probe::collect_host_overview).await?;
    let telemetry = TelemetryHub::start(Arc::clone(&shutdown));
    let tracker = ControlStateTracker::default();
    let hostname = agent_name.unwrap_or_else(|| overview.hostname.clone());
    let os_label = format!("{} {}", overview.os_name, overview.os_version);
    let cpu_label = overview.cpu_brand.clone();

    let connect_url = normalize_ws_agent_url(&hub_ws_url, agent_token.trim());
    let mut attempt: u32 = 0;

    tracing::info!(
        hub_url = %hub_ws_url,
        hostname = %hostname,
        "Starting Sentinel Outbound Reverse Agent"
    );

    while !shutdown.load(Ordering::Acquire) {
        match connect_async(&connect_url).await {
            Ok((ws_stream, _)) => {
                attempt = 0;
                tracing::info!("Connected to Sentinel Control Hub via Reverse WebSocket");
                let (mut sink, mut stream) = ws_stream.split();

                let initial = telemetry.latest_snapshot().snapshot;
                let hello = json!({
                    "type": "agent_hello",
                    "hostname": hostname,
                    "os_label": os_label,
                    "cpu_label": cpu_label,
                    "snapshot": initial,
                });
                if sink
                    .send(WsClientMsg::Text(hello.to_string().into()))
                    .await
                    .is_err()
                {
                    continue;
                }

                let mut rx = telemetry.subscribe();
                let _guard = telemetry.register_client(false);

                while !shutdown.load(Ordering::Acquire) {
                    tokio::select! {
                        changed = rx.changed() => {
                            if changed.is_err() {
                                break;
                            }
                            let frame = rx.borrow_and_update().clone();
                            let msg = json!({
                                "type": "agent_tick",
                                "snapshot": frame.as_ref(),
                            });
                            if sink.send(WsClientMsg::Text(msg.to_string().into())).await.is_err() {
                                break;
                            }
                        }
                        inbound = stream.next() => {
                            match inbound {
                                Some(Ok(WsClientMsg::Text(raw))) => {
                                    if let Ok(cmd) = serde_json::from_str::<RemoteCommandEnvelope>(&raw) {
                                        let outcome = execute_local_agent_command(
                                            &telemetry,
                                            &tracker,
                                            &cmd.action,
                                            cmd.payload,
                                        ).await;
                                        let reply = match outcome {
                                            Ok(payload) => json!({
                                                "type": "agent_command_result",
                                                "req_id": cmd.req_id,
                                                "ok": true,
                                                "payload": payload,
                                            }),
                                            Err(err) => json!({
                                                "type": "agent_command_result",
                                                "req_id": cmd.req_id,
                                                "ok": false,
                                                "error": err,
                                            }),
                                        };
                                        if sink.send(WsClientMsg::Text(reply.to_string().into())).await.is_err() {
                                            break;
                                        }
                                    }
                                }
                                Some(Ok(WsClientMsg::Close(_))) | None | Some(Err(_)) => break,
                                Some(Ok(_)) => {}
                            }
                        }
                    }
                }
            }
            Err(err) => {
                attempt += 1;
                let backoff_secs = (2_u64.saturating_pow(attempt.min(4))).min(15);
                tracing::warn!(error = %err, retry_secs = backoff_secs, "Reverse Hub connection failed, retrying");
                tokio::time::sleep(Duration::from_secs(backoff_secs)).await;
            }
        }
    }

    Ok(())
}

async fn execute_local_agent_command(
    telemetry: &TelemetryHub,
    tracker: &ControlStateTracker,
    action: &str,
    payload: Value,
) -> Result<Value, String> {
    let current_pid = std::process::id();
    let frame = telemetry.latest_snapshot().snapshot;
    let tracker_clone = tracker.clone();
    let action_owned = action.to_owned();

    tokio::task::spawn_blocking(move || match action_owned.as_str() {
        "overview" => {
            let ov = local_probe::collect_host_overview();
            serde_json::to_value(ov).map_err(|e| e.to_string())
        }
        "details" => {
            let details = win32_controls::collect_process_details(&frame, &tracker_clone);
            serde_json::to_value(details).map_err(|e| e.to_string())
        }
        "priority" => {
            let pid = payload["pid"]
                .as_u64()
                .and_then(|v| u32::try_from(v).ok())
                .ok_or_else(|| "Missing pid".to_owned())?;
            let req: SetPriorityRequest = serde_json::from_value(payload)
                .map_err(|e| format!("Invalid priority payload: {e}"))?;
            let res =
                win32_controls::set_process_priority(Some(&frame), pid, &req.priority, current_pid)
                    .map_err(|e| e.to_string())?;
            serde_json::to_value(res).map_err(|e| e.to_string())
        }
        "affinity" => {
            let pid = payload["pid"]
                .as_u64()
                .and_then(|v| u32::try_from(v).ok())
                .ok_or_else(|| "Missing pid".to_owned())?;
            let req: SetAffinityRequest = serde_json::from_value(payload)
                .map_err(|e| format!("Invalid affinity payload: {e}"))?;
            let res = win32_controls::set_process_affinity(
                Some(&frame),
                pid,
                req.affinity_mask,
                current_pid,
            )
            .map_err(|e| e.to_string())?;
            serde_json::to_value(res).map_err(|e| e.to_string())
        }
        "efficiency" => {
            let pid = payload["pid"]
                .as_u64()
                .and_then(|v| u32::try_from(v).ok())
                .ok_or_else(|| "Missing pid".to_owned())?;
            let req: SetEfficiencyRequest = serde_json::from_value(payload)
                .map_err(|e| format!("Invalid efficiency payload: {e}"))?;
            let res = win32_controls::set_process_efficiency_mode(
                Some(&frame),
                pid,
                req.enabled,
                current_pid,
                &tracker_clone,
            )
            .map_err(|e| e.to_string())?;
            serde_json::to_value(res).map_err(|e| e.to_string())
        }
        "suspend" => {
            let pid = payload["pid"]
                .as_u64()
                .and_then(|v| u32::try_from(v).ok())
                .ok_or_else(|| "Missing pid".to_owned())?;
            let req: SuspendResumeRequest = serde_json::from_value(payload)
                .map_err(|e| format!("Invalid suspend payload: {e}"))?;
            let res = win32_controls::set_process_suspended(
                Some(&frame),
                pid,
                req.suspend,
                current_pid,
                &tracker_clone,
            )
            .map_err(|e| e.to_string())?;
            serde_json::to_value(res).map_err(|e| e.to_string())
        }
        "startup_list" => {
            let list = win32_controls::list_startup_apps();
            serde_json::to_value(list).map_err(|e| e.to_string())
        }
        "startup_toggle" => {
            let req: ToggleStartupRequest = serde_json::from_value(payload)
                .map_err(|e| format!("Invalid startup toggle payload: {e}"))?;
            let res = win32_controls::toggle_startup_app(req.scope, &req.name, req.enabled)
                .map_err(|e| e.to_string())?;
            serde_json::to_value(res).map_err(|e| e.to_string())
        }
        "users" => {
            let sessions = win32_controls::list_user_sessions(&frame);
            serde_json::to_value(sessions).map_err(|e| e.to_string())
        }
        "services_list" => {
            let svcs = win32_controls::list_windows_services().map_err(|e| e.to_string())?;
            serde_json::to_value(svcs).map_err(|e| e.to_string())
        }
        "service_control" => {
            let name = payload["name"]
                .as_str()
                .ok_or_else(|| "Missing service name".to_owned())?
                .to_owned();
            let req: ServiceControlRequest = serde_json::from_value(payload)
                .map_err(|e| format!("Invalid service control payload: {e}"))?;
            let res = win32_controls::control_windows_service(&name, &req.action)
                .map_err(|e| e.to_string())?;
            serde_json::to_value(res).map_err(|e| e.to_string())
        }
        "trim_ram" => {
            let res = win32_perf::trim_all_working_sets(current_pid);
            serde_json::to_value(res).map_err(|e| e.to_string())
        }
        "terminate" => {
            let pid = payload["pid"]
                .as_u64()
                .and_then(|v| u32::try_from(v).ok())
                .ok_or_else(|| "Missing pid".to_owned())?;
            let req: TerminateProcessRequest =
                serde_json::from_value(payload).unwrap_or(TerminateProcessRequest {
                    tree: false,
                    signal: None,
                });
            let res = win32_perf::terminate_process_with_signal(
                pid,
                req.tree,
                current_pid,
                req.signal.as_deref(),
            )
            .map_err(|e| e.to_string())?;
            serde_json::to_value(res).map_err(|e| e.to_string())
        }
        "panic" => {
            let req: PanicReliefRequest = serde_json::from_value(payload)
                .map_err(|e| format!("Invalid panic payload: {e}"))?;
            let empty_wl = HashSet::new();
            let top_n = req.top_n.unwrap_or(3).clamp(1, 10);
            let candidate_pids: Vec<u32> = match req.target_pids {
                Some(pids) if !pids.is_empty() => pids,
                _ => select_top_offenders(&frame, &empty_wl, current_pid, top_n)
                    .into_iter()
                    .map(|c| c.pid)
                    .collect(),
            };

            let mut affected = Vec::new();
            let mut skipped_protected = Vec::new();
            let mut trimmed_processes = 0_usize;
            let mut reclaimed_bytes = 0_u64;

            if matches!(
                req.mode,
                PanicReliefMode::TrimRam | PanicReliefMode::FullRelief
            ) {
                let trim = win32_perf::trim_all_working_sets(current_pid);
                trimmed_processes = trim.trimmed_processes;
                reclaimed_bytes = trim.reclaimed_bytes;
            }

            if req.mode != PanicReliefMode::TrimRam {
                for pid in candidate_pids {
                    let proc_name = frame
                        .processes
                        .iter()
                        .find(|p| p.pid == pid)
                        .map(|p| p.name.clone())
                        .unwrap_or_else(|| format!("PID {pid}"));
                    if is_hard_protected_process(&proc_name, pid, current_pid) {
                        skipped_protected.push(pid);
                        continue;
                    }
                    match req.mode {
                        PanicReliefMode::ThrottleTop | PanicReliefMode::FullRelief => {
                            let res = win32_controls::set_process_efficiency_mode(
                                Some(&frame),
                                pid,
                                true,
                                current_pid,
                                &tracker_clone,
                            );
                            affected.push(PanicReliefActionItem {
                                pid,
                                name: proc_name,
                                action: "throttle".into(),
                                outcome: if res.is_ok() { "success" } else { "error" }.into(),
                                detail: "EcoQoS".into(),
                            });
                        }
                        PanicReliefMode::SuspendTop => {
                            let res = win32_controls::set_process_suspended(
                                Some(&frame),
                                pid,
                                true,
                                current_pid,
                                &tracker_clone,
                            );
                            affected.push(PanicReliefActionItem {
                                pid,
                                name: proc_name,
                                action: "suspend".into(),
                                outcome: if res.is_ok() { "success" } else { "error" }.into(),
                                detail: "Suspended".into(),
                            });
                        }
                        PanicReliefMode::KillTop | PanicReliefMode::KillTreeTop => {
                            let tree = req.mode == PanicReliefMode::KillTreeTop;
                            let res = win32_perf::terminate_process_native(pid, tree, current_pid);
                            affected.push(PanicReliefActionItem {
                                pid,
                                name: proc_name,
                                action: if tree { "kill_tree" } else { "kill" }.into(),
                                outcome: if res.is_ok() { "success" } else { "error" }.into(),
                                detail: if tree { "Terminate Tree" } else { "Terminate" }.into(),
                            });
                        }
                        PanicReliefMode::TrimRam => {}
                    }
                }
            }

            let out = PanicReliefResult {
                mode: req.mode,
                affected,
                skipped_protected,
                trimmed_processes,
                reclaimed_bytes,
            };
            serde_json::to_value(out).map_err(|e| e.to_string())
        }
        other => Err(format!("Unsupported remote agent command: {other}")),
    })
    .await
    .map_err(|e| format!("Agent worker panicked: {e}"))?
}

use chrono::Utc;
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{broadcast, Notify};
use uuid::Uuid;

use crate::domain::entities::telemetry::{ProcessItem, TelemetryFrame};
use crate::domain::entities::watchdog::{
    OffenderCandidate, SpikeEvent, WatchdogAction, WatchdogMetric, WatchdogRule,
};
use crate::domain::policies::hard_whitelist::is_hard_protected_process;
use crate::domain::repositories::{AuditRepository, WatchdogRepository};
use crate::infrastructure::system::telemetry_hub::TelemetryHub;
use crate::infrastructure::system::win32_controls::{self, ControlStateTracker};
use crate::infrastructure::system::win32_perf;

#[derive(Debug, Clone)]
pub struct WatchdogTrigger {
    pub rule_id: String,
    pub rule_name: String,
    pub metric: WatchdogMetric,
    pub action: WatchdogAction,
    pub observed_value: f64,
    pub target_pid: Option<u32>,
    pub target_name: Option<String>,
}

#[derive(Default)]
pub struct WatchdogEvaluator {
    breach_since: HashMap<String, Instant>,
    last_fired: HashMap<String, Instant>,
}

impl WatchdogEvaluator {
    pub fn evaluate_frame(
        &mut self,
        frame: &TelemetryFrame,
        rules: &[WatchdogRule],
        custom_whitelist: &HashSet<String>,
        current_pid: u32,
        now: Instant,
    ) -> Vec<WatchdogTrigger> {
        let mut triggers = Vec::new();
        let mut active_keys = HashSet::new();

        for rule in rules {
            if !rule.enabled {
                continue;
            }

            let evaluation = match rule.metric {
                WatchdogMetric::TotalCpu => {
                    let val = f64::from(frame.cpu.total_usage_pct);
                    if val >= rule.threshold {
                        let offender = select_top_offender_for_pattern(
                            &frame.processes,
                            rule.process_pattern.as_deref(),
                            custom_whitelist,
                            current_pid,
                            true,
                        );
                        Some((
                            val,
                            offender.map(|p| p.pid),
                            offender.map(|p| p.name.clone()),
                        ))
                    } else {
                        None
                    }
                }
                WatchdogMetric::TotalRamPct => {
                    let val = f64::from(frame.memory.usage_pct);
                    if val >= rule.threshold {
                        let offender = select_top_offender_for_pattern(
                            &frame.processes,
                            rule.process_pattern.as_deref(),
                            custom_whitelist,
                            current_pid,
                            false,
                        );
                        Some((
                            val,
                            offender.map(|p| p.pid),
                            offender.map(|p| p.name.clone()),
                        ))
                    } else {
                        None
                    }
                }
                WatchdogMetric::ProcessCpu => {
                    find_process_breach(
                        &frame.processes,
                        rule.process_pattern.as_deref(),
                        custom_whitelist,
                        current_pid,
                        true,
                        rule.threshold,
                    )
                    .map(|(p, val)| (val, Some(p.pid), Some(p.name.clone())))
                }
                WatchdogMetric::ProcessRamMb => {
                    find_process_breach(
                        &frame.processes,
                        rule.process_pattern.as_deref(),
                        custom_whitelist,
                        current_pid,
                        false,
                        rule.threshold,
                    )
                    .map(|(p, val)| (val, Some(p.pid), Some(p.name.clone())))
                }
            };

            let key = rule.id.clone();
            if let Some((observed_value, target_pid, target_name)) = evaluation {
                active_keys.insert(key.clone());
                let first_seen = *self.breach_since.entry(key.clone()).or_insert(now);
                let sustained = now.saturating_duration_since(first_seen);
                let req_duration = Duration::from_secs(rule.duration_secs.max(1) as u64);

                if sustained >= req_duration {
                    let cooldown = Duration::from_secs(rule.cooldown_secs.max(5) as u64);
                    let in_cooldown = self
                        .last_fired
                        .get(&key)
                        .is_some_and(|prev| now.saturating_duration_since(*prev) < cooldown);

                    if !in_cooldown {
                        self.last_fired.insert(key.clone(), now);
                        self.breach_since.insert(key, now);
                        triggers.push(WatchdogTrigger {
                            rule_id: rule.id.clone(),
                            rule_name: rule.name.clone(),
                            metric: rule.metric,
                            action: rule.action,
                            observed_value,
                            target_pid,
                            target_name,
                        });
                    }
                }
            }
        }

        self.breach_since.retain(|k, _| active_keys.contains(k));
        triggers
    }
}

fn is_whitelisted(
    proc_item: &ProcessItem,
    custom_whitelist: &HashSet<String>,
    current_pid: u32,
) -> bool {
    if proc_item.is_protected || is_hard_protected_process(&proc_item.name, proc_item.pid, current_pid)
    {
        return true;
    }
    custom_whitelist.contains(&proc_item.name.to_ascii_lowercase())
}

fn matches_pattern(name: &str, pattern: Option<&str>) -> bool {
    let Some(raw) = pattern.map(str::trim).filter(|p| !p.is_empty()) else {
        return true;
    };
    let lower_name = name.to_ascii_lowercase();
    let lower_pat = raw.to_ascii_lowercase();
    if lower_pat == "*" {
        return true;
    }
    let clean = lower_pat.trim_matches('*');
    if clean.is_empty() {
        return true;
    }
    lower_name.contains(clean)
}

fn select_top_offender_for_pattern<'a>(
    processes: &'a [ProcessItem],
    pattern: Option<&str>,
    custom_whitelist: &HashSet<String>,
    current_pid: u32,
    by_cpu: bool,
) -> Option<&'a ProcessItem> {
    processes
        .iter()
        .filter(|p| !is_whitelisted(p, custom_whitelist, current_pid))
        .filter(|p| matches_pattern(&p.name, pattern))
        .max_by(|a, b| {
            if by_cpu {
                a.cpu_pct
                    .partial_cmp(&b.cpu_pct)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| a.memory_bytes.cmp(&b.memory_bytes))
            } else {
                a.memory_bytes
                    .cmp(&b.memory_bytes)
                    .then_with(|| {
                        a.cpu_pct
                            .partial_cmp(&b.cpu_pct)
                            .unwrap_or(std::cmp::Ordering::Equal)
                    })
            }
        })
}

fn find_process_breach<'a>(
    processes: &'a [ProcessItem],
    pattern: Option<&str>,
    custom_whitelist: &HashSet<String>,
    current_pid: u32,
    by_cpu: bool,
    threshold: f64,
) -> Option<(&'a ProcessItem, f64)> {
    let top = select_top_offender_for_pattern(
        processes,
        pattern,
        custom_whitelist,
        current_pid,
        by_cpu,
    )?;

    let value = if by_cpu {
        f64::from(top.cpu_pct)
    } else {
        (top.memory_bytes as f64) / (1024.0 * 1024.0)
    };

    if value >= threshold {
        Some((top, value))
    } else {
        None
    }
}

pub fn select_top_offenders(
    frame: &TelemetryFrame,
    custom_whitelist: &HashSet<String>,
    current_pid: u32,
    limit: usize,
) -> Vec<OffenderCandidate> {
    let total_mem = frame.memory.total_bytes.max(1) as f64;
    let mut candidates: Vec<OffenderCandidate> = frame
        .processes
        .iter()
        .filter(|p| !is_whitelisted(p, custom_whitelist, current_pid))
        .map(|p| {
            let mem_pct = ((p.memory_bytes as f64) / total_mem) * 100.0;
            let score = p.cpu_pct + (mem_pct as f32 * 1.4);
            let category = match p.category {
                crate::domain::entities::telemetry::ProcessCategory::App => "app",
                crate::domain::entities::telemetry::ProcessCategory::Background => "background",
                crate::domain::entities::telemetry::ProcessCategory::Windows => "windows",
            };
            OffenderCandidate {
                pid: p.pid,
                name: p.name.clone(),
                cpu_pct: p.cpu_pct,
                memory_bytes: p.memory_bytes,
                memory_mb: (p.memory_bytes as f64) / (1024.0 * 1024.0),
                category: category.to_owned(),
                severity_score: score,
                user: p.user.clone(),
            }
        })
        .collect();

    candidates.sort_by(|a, b| {
        b.severity_score
            .partial_cmp(&a.severity_score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.memory_bytes.cmp(&a.memory_bytes))
    });
    candidates.truncate(limit);
    candidates
}

#[derive(Clone)]
pub struct WatchdogEngine {
    alert_tx: broadcast::Sender<SpikeEvent>,
    rules_notify: Arc<Notify>,
    active_rule_count: Arc<AtomicUsize>,
}

impl WatchdogEngine {
    pub fn start(
        telemetry: TelemetryHub,
        watchdog_repo: Arc<dyn WatchdogRepository>,
        audit_repo: Arc<dyn AuditRepository>,
        control_tracker: ControlStateTracker,
        shutdown: Arc<AtomicBool>,
    ) -> Self {
        let (alert_tx, _) = broadcast::channel(64);
        let rules_notify = Arc::new(Notify::new());
        let active_rule_count = Arc::new(AtomicUsize::new(0));

        let tx_clone = alert_tx.clone();
        let notify_clone = Arc::clone(&rules_notify);
        let active_clone = Arc::clone(&active_rule_count);

        tokio::spawn(async move {
            let mut rx = telemetry.subscribe();
            let mut evaluator = WatchdogEvaluator::default();
            let mut cached_rules = watchdog_repo.list_rules("local").await.unwrap_or_default();
            let mut cached_whitelist: HashSet<String> = watchdog_repo
                .list_whitelist("local")
                .await
                .unwrap_or_default()
                .into_iter()
                .map(|w| w.process_name.to_ascii_lowercase())
                .collect();

            let update_active_flag = |rules: &[WatchdogRule]| {
                let count = rules.iter().filter(|r| r.enabled).count();
                active_clone.store(count, Ordering::Relaxed);
                telemetry.set_watchdog_active(count > 0);
            };
            update_active_flag(&cached_rules);

            let mut last_reload = Instant::now();
            let current_pid = std::process::id();

            while !shutdown.load(Ordering::Acquire) {
                tokio::select! {
                    changed = rx.changed() => {
                        if changed.is_err() || shutdown.load(Ordering::Acquire) {
                            break;
                        }
                        if last_reload.elapsed() >= Duration::from_secs(5) {
                            if let Ok(r) = watchdog_repo.list_rules("local").await {
                                cached_rules = r;
                            }
                            if let Ok(w) = watchdog_repo.list_whitelist("local").await {
                                cached_whitelist = w.into_iter().map(|e| e.process_name.to_ascii_lowercase()).collect();
                            }
                            update_active_flag(&cached_rules);
                            last_reload = Instant::now();
                        }

                        let frame = rx.borrow_and_update().clone();
                        let triggers = evaluator.evaluate_frame(
                            &frame,
                            &cached_rules,
                            &cached_whitelist,
                            current_pid,
                            Instant::now(),
                        );

                        for trig in triggers {
                            let outcome_action = execute_trigger_action(
                                &frame,
                                &trig,
                                current_pid,
                                &control_tracker,
                            )
                            .await;

                            let event = SpikeEvent {
                                id: Uuid::now_v7().to_string(),
                                pc_id: "local".into(),
                                rule_id: Some(trig.rule_id.clone()),
                                metric: trig.metric.as_str().into(),
                                observed_value: trig.observed_value,
                                process_name: trig.target_name.clone(),
                                pid: trig.target_pid,
                                action_taken: outcome_action.clone(),
                                created_at: Utc::now(),
                            };

                            let _ = watchdog_repo.record_spike(event.clone()).await;
                            let target_label = match (&trig.target_name, trig.target_pid) {
                                (Some(name), Some(pid)) => format!("{name} (PID {pid})"),
                                _ => format!("Host ({})", trig.metric.as_str()),
                            };
                            let _ = audit_repo
                                .record_audit(
                                    "local".into(),
                                    "watchdog".into(),
                                    format!("watchdog.{}", trig.action.as_str()),
                                    target_label,
                                    outcome_action.clone(),
                                    Some(
                                        json!({
                                            "rule_name": trig.rule_name,
                                            "metric": trig.metric.as_str(),
                                            "observed_value": trig.observed_value,
                                        })
                                        .to_string(),
                                    ),
                                )
                                .await;

                            let _ = tx_clone.send(event);
                        }
                    }
                    _ = notify_clone.notified() => {
                        if let Ok(r) = watchdog_repo.list_rules("local").await {
                            cached_rules = r;
                        }
                        if let Ok(w) = watchdog_repo.list_whitelist("local").await {
                            cached_whitelist = w.into_iter().map(|e| e.process_name.to_ascii_lowercase()).collect();
                        }
                        update_active_flag(&cached_rules);
                        last_reload = Instant::now();
                    }
                }
            }
        });

        Self {
            alert_tx,
            rules_notify,
            active_rule_count,
        }
    }

    pub fn subscribe_alerts(&self) -> broadcast::Receiver<SpikeEvent> {
        self.alert_tx.subscribe()
    }

    pub fn notify_rules_changed(&self) {
        self.rules_notify.notify_one();
    }

    pub fn active_rules(&self) -> usize {
        self.active_rule_count.load(Ordering::Relaxed)
    }
}

async fn execute_trigger_action(
    frame: &Arc<TelemetryFrame>,
    trig: &WatchdogTrigger,
    current_pid: u32,
    tracker: &ControlStateTracker,
) -> String {
    if trig.action == WatchdogAction::Alert {
        return "alerted".into();
    }
    let Some(pid) = trig.target_pid else {
        return "alerted_no_target".into();
    };

    let frame_clone = Arc::clone(frame);
    let action = trig.action;
    let tracker_clone = tracker.clone();

    tokio::task::spawn_blocking(move || match action {
        WatchdogAction::Alert => "alerted".to_owned(),
        WatchdogAction::Throttle => {
            match win32_controls::set_process_efficiency_mode(
                Some(&frame_clone),
                pid,
                true,
                current_pid,
                &tracker_clone,
            ) {
                Ok(_) => "throttled_ecoqos".to_owned(),
                Err(e) => format!("throttle_failed:{e}"),
            }
        }
        WatchdogAction::Suspend => {
            match win32_controls::set_process_suspended(
                Some(&frame_clone),
                pid,
                true,
                current_pid,
                &tracker_clone,
            ) {
                Ok(_) => "suspended".to_owned(),
                Err(e) => format!("suspend_failed:{e}"),
            }
        }
        WatchdogAction::Kill => match win32_perf::terminate_process_native(pid, false, current_pid) {
            Ok(_) => "killed".to_owned(),
            Err(e) => format!("kill_failed:{e}"),
        },
        WatchdogAction::KillTree => {
            match win32_perf::terminate_process_native(pid, true, current_pid) {
                Ok(_) => "killed_tree".to_owned(),
                Err(e) => format!("kill_tree_failed:{e}"),
            }
        }
    })
    .await
    .unwrap_or_else(|_| "worker_error".into())
}

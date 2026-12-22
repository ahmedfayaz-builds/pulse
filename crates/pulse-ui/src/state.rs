//! Application state, configuration mapping, async engine bridge, and history persistence.

use std::net::IpAddr;
use std::sync::Arc;

use pulse_core::config::{
    CongestionAlgo, Direction, Mode, Preset, Protocol, StopCondition, TestConfig,
};
use pulse_core::engine::run_native;
use pulse_core::health::{HealthStatus, HealthVerdict, build_verdict};
use pulse_core::history::{AppHistory, RunRecord};
use pulse_core::parser::{IperfEvent, TelemetryMsg};
use pulse_core::report::{IntervalSample, SessionReport};
use pulse_core::runner::{resolve_iperf3_binary, run_iperf};
use rune::{AppHandle, ColorScheme, TextEdit, Tx};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavTab {
    Monitor,
    Parameters,
    History,
    Console,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunStatus {
    Idle,
    Running,
    Listening,
    Stopping,
    Complete,
    Error,
}

impl RunStatus {
    pub fn is_active(self) -> bool {
        matches!(self, Self::Running | Self::Listening | Self::Stopping)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Idle => "Idle",
            Self::Running => "Running",
            Self::Listening => "Listening",
            Self::Stopping => "Stopping",
            Self::Complete => "Complete",
            Self::Error => "Error",
        }
    }
}

pub const DIRECTIONS: [&str; 3] = ["Upload", "Download (-R)", "Both (--bidir)"];
pub const PROTOCOLS: [&str; 3] = ["TCP", "UDP (-u)", "SCTP (--sctp)"];
pub const STOP_MODES: [&str; 3] = ["Time (s)", "Bytes (-n)", "Blocks (-k)"];
pub const CONGESTION_ALGOS: [&str; 4] = ["Auto", "cubic", "bbr", "reno"];

const MAX_LOG_LINES: usize = 400;

pub fn make_edit(initial: &str) -> TextEdit {
    let mut e = TextEdit::default();
    e.replace_text(initial);
    e
}

pub fn set_edit(edit: &mut TextEdit, value: &str) {
    edit.replace_text(value);
}

pub fn parse_udp_rate_and_burst(s: &str) -> (u64, Option<u32>) {
    let mut parts = s.trim().splitn(2, '/');
    let rate = parse_bps_rate(parts.next().unwrap_or("10M"));
    let burst = parts.next().and_then(|b| b.trim().parse::<u32>().ok());
    (rate, burst)
}

pub fn parse_bps_rate(s: &str) -> u64 {
    let t = s.trim().to_uppercase();
    if let Some(num) = t.strip_suffix('G') {
        (num.parse::<f64>().unwrap_or(10.0) * 1_000_000_000.0) as u64
    } else if let Some(num) = t.strip_suffix('M') {
        (num.parse::<f64>().unwrap_or(10.0) * 1_000_000.0) as u64
    } else if let Some(num) = t.strip_suffix('K') {
        (num.parse::<f64>().unwrap_or(10.0) * 1_000.0) as u64
    } else {
        t.parse::<u64>().unwrap_or(10_000_000)
    }
}

pub fn parse_size_bytes(s: &str) -> Option<u64> {
    let t = s.trim().to_uppercase();
    if t.is_empty() {
        return None;
    }
    if let Some(num) = t.strip_suffix('G') {
        num.parse::<f64>()
            .ok()
            .map(|v| (v * 1024.0 * 1024.0 * 1024.0) as u64)
    } else if let Some(num) = t.strip_suffix('M') {
        num.parse::<f64>().ok().map(|v| (v * 1024.0 * 1024.0) as u64)
    } else if let Some(num) = t.strip_suffix('K') {
        num.parse::<f64>().ok().map(|v| (v * 1024.0) as u64)
    } else {
        t.parse::<u64>().ok()
    }
}

pub fn readiness_labels(
    mbps: f64,
    jitter: Option<f64>,
    loss: Option<f64>,
) -> (&'static str, &'static str, &'static str) {
    let stream = if mbps >= 25.0 {
        "Ready"
    } else if mbps >= 5.0 {
        "HD only"
    } else {
        "Limited"
    };
    let jit = jitter.unwrap_or(0.0);
    let lst = loss.unwrap_or(0.0);
    let calls = if mbps >= 3.0 && jit < 20.0 && lst <= 1.0 {
        "Clear"
    } else {
        "Unstable"
    };
    let gaming = if mbps >= 5.0 && jit < 10.0 && lst <= 0.2 {
        "Optimal"
    } else if jit < 25.0 {
        "Playable"
    } else {
        "High lag"
    };
    (stream, calls, gaming)
}

pub struct AppState {
    pub app_handle: Option<AppHandle<AppState>>,
    pub tokio_rt: Arc<tokio::runtime::Runtime>,
    pub active_cancel: Option<CancellationToken>,
    pub persist_history: bool,

    pub history: AppHistory,
    pub last_report: Option<SessionReport>,

    pub tab: NavTab,
    pub graph_mode: bool,
    pub chart_hover: Option<usize>,
    pub dark_mode: bool,

    pub is_server: bool,
    pub host: TextEdit,
    pub port: TextEdit,
    pub active_preset: Option<Preset>,

    // Pro iPerf3 parameters
    pub direction_idx: usize,
    pub protocol_idx: usize,
    pub stop_mode_idx: usize,
    pub congestion_idx: usize,
    pub select_open: Option<&'static str>,
    pub parallel_streams: TextEdit,
    pub duration_val: TextEdit,
    pub omit_secs: TextEdit,
    pub interval_secs: TextEdit,
    pub udp_bandwidth: TextEdit,
    pub window_size: TextEdit,
    pub mss_size: TextEdit,
    pub dscp_val: TextEdit,
    pub bind_ip: TextEdit,
    pub custom_iperf_path: TextEdit,
    pub server_one_off: bool,

    // Live telemetry
    pub status: RunStatus,
    pub live_mbps: f64,
    pub avg_mbps: f64,
    pub peak_mbps: f64,
    pub samples_mbps: Vec<f32>,
    pub sample_labels: Vec<String>,
    pub report_samples: Vec<IntervalSample>,
    pub retransmits: Option<u64>,
    pub jitter_ms: Option<f64>,
    pub loss_percent: Option<f64>,
    pub verdict: HealthVerdict,
    pub status_message: String,
    pub error_banner: Option<String>,
    pub logs: Vec<String>,
    pub active_run_cfg: Option<TestConfig>,
}

impl AppState {
    pub fn new(persist_history: bool) -> Self {
        let history = if persist_history {
            AppHistory::load()
        } else {
            AppHistory::default()
        };
        let rt = tokio::runtime::Runtime::new().expect("tokio runtime");

        Self {
            app_handle: None,
            tokio_rt: Arc::new(rt),
            active_cancel: None,
            persist_history,
            dark_mode: history.dark_mode,
            host: make_edit(&history.last_host),
            port: make_edit(&history.last_port.to_string()),
            history,
            last_report: None,
            tab: NavTab::Monitor,
            graph_mode: false,
            chart_hover: None,
            is_server: false,
            active_preset: Some(Preset::MaxSpeed),
            direction_idx: 1,
            protocol_idx: 0,
            stop_mode_idx: 0,
            congestion_idx: 0,
            select_open: None,
            parallel_streams: make_edit("4"),
            duration_val: make_edit("10"),
            omit_secs: make_edit("2"),
            interval_secs: make_edit("1.0"),
            udp_bandwidth: make_edit("10M"),
            window_size: TextEdit::default(),
            mss_size: TextEdit::default(),
            dscp_val: TextEdit::default(),
            bind_ip: TextEdit::default(),
            custom_iperf_path: TextEdit::default(),
            server_one_off: false,
            status: RunStatus::Idle,
            live_mbps: 0.0,
            avg_mbps: 0.0,
            peak_mbps: 0.0,
            samples_mbps: Vec::new(),
            sample_labels: Vec::new(),
            report_samples: Vec::new(),
            retransmits: None,
            jitter_ms: None,
            loss_percent: None,
            verdict: HealthVerdict {
                overall: HealthStatus::Unknown,
                retransmits_status: HealthStatus::Unknown,
                jitter_status: HealthStatus::Unknown,
                loss_status: HealthStatus::Unknown,
                summary_line: "Choose a preset or press Start test".into(),
            },
            status_message: "Choose a preset or press Start test".into(),
            error_banner: None,
            logs: Vec::new(),
            active_run_cfg: None,
        }
    }

    pub fn build_config(&self) -> TestConfig {
        let port = self.port.text.trim().parse::<u16>().unwrap_or(5201);
        let mode = if self.is_server {
            Mode::Server {
                one_off: self.server_one_off,
            }
        } else {
            Mode::Client {
                host: self.host.text.clone(),
            }
        };

        let direction = match self.direction_idx {
            0 => Direction::Upload,
            1 => Direction::ReverseDownload,
            _ => Direction::Bidirectional,
        };

        let congestion = match self.congestion_idx {
            1 => Some(CongestionAlgo::Cubic),
            2 => Some(CongestionAlgo::Bbr),
            3 => Some(CongestionAlgo::Reno),
            _ => None,
        };

        let protocol = match self.protocol_idx {
            1 => {
                let (target_bps, burst_packets) = parse_udp_rate_and_burst(&self.udp_bandwidth.text);
                Protocol::Udp {
                    target_bps,
                    burst_packets,
                }
            }
            2 => Protocol::Sctp,
            _ => Protocol::Tcp { congestion },
        };

        let stop = match self.stop_mode_idx {
            1 => StopCondition::Bytes(
                parse_size_bytes(&self.duration_val.text).unwrap_or(100 * 1024 * 1024),
            ),
            2 => StopCondition::Blocks(self.duration_val.text.trim().parse::<u64>().unwrap_or(1000)),
            _ => StopCondition::Seconds(self.duration_val.text.trim().parse::<u32>().unwrap_or(10)),
        };

        TestConfig {
            mode,
            port,
            bind_addr: self.bind_ip.text.trim().parse::<IpAddr>().ok(),
            protocol,
            direction,
            parallel_streams: self.parallel_streams.text.trim().parse::<u8>().unwrap_or(1),
            window_bytes: parse_size_bytes(&self.window_size.text),
            mss: self.mss_size.text.trim().parse::<u16>().ok(),
            dscp: {
                let d = self.dscp_val.text.trim().to_string();
                if d.is_empty() { None } else { Some(d) }
            },
            stop,
            omit_seconds: self.omit_secs.text.trim().parse::<u32>().unwrap_or(0),
            interval_secs: self.interval_secs.text.trim().parse::<f32>().unwrap_or(1.0),
        }
    }

    pub fn direction_label(&self) -> &'static str {
        match self.direction_idx {
            0 => "Upload",
            1 => "Download",
            _ => "Bidirectional",
        }
    }

    pub fn protocol_short(&self) -> &'static str {
        match self.protocol_idx {
            1 => "UDP",
            2 => "SCTP",
            _ => "TCP",
        }
    }

    /// Signature telemetry strip line shown above the stage.
    pub fn telemetry_summary_line(&self) -> String {
        let port = self.port.text.trim();
        let port = if port.is_empty() { "5201" } else { port };
        if self.is_server {
            let mode = if self.server_one_off { "One-off" } else { "Continuous" };
            format!("Server · {mode} · Port {port}")
        } else {
            let streams = self.parallel_streams.text.trim().parse::<u8>().unwrap_or(1);
            let s_word = if streams == 1 { "stream" } else { "streams" };
            let host = self.host.text.trim();
            let host = if host.is_empty() { "no host" } else { host };
            format!(
                "{} · {} · {streams} {s_word} · {host}:{port}",
                self.protocol_short(),
                self.direction_label(),
            )
        }
    }

    pub fn apply_preset(&mut self, preset: Preset) {
        if self.status.is_active() {
            return;
        }
        let cfg = TestConfig::from_preset(preset, self.host.text.clone());
        self.active_preset = Some(preset);
        self.direction_idx = match cfg.direction {
            Direction::Upload => 0,
            Direction::ReverseDownload => 1,
            Direction::Bidirectional => 2,
        };
        match cfg.protocol {
            Protocol::Tcp { .. } => self.protocol_idx = 0,
            Protocol::Udp { .. } => {
                self.protocol_idx = 1;
                set_edit(&mut self.udp_bandwidth, "10M");
            }
            Protocol::Sctp => self.protocol_idx = 2,
        }
        set_edit(&mut self.parallel_streams, &cfg.parallel_streams.to_string());
        self.stop_mode_idx = 0;
        if let StopCondition::Seconds(s) = cfg.stop {
            set_edit(&mut self.duration_val, &s.to_string());
        }
        set_edit(&mut self.omit_secs, &cfg.omit_seconds.to_string());
        set_edit(&mut self.interval_secs, &format!("{:.1}", cfg.interval_secs));
        set_edit(&mut self.dscp_val, cfg.dscp.as_deref().unwrap_or(""));
        self.error_banner = None;
    }

    pub fn toggle_theme(&mut self, tx: &mut Tx) {
        self.dark_mode = !self.dark_mode;
        let scheme = if self.dark_mode {
            ColorScheme::Dark
        } else {
            ColorScheme::Light
        };
        tx.set_color_scheme(scheme);
        if let Some(handle) = &self.app_handle {
            handle.set_color_scheme(scheme);
        }
        if self.persist_history {
            self.history.dark_mode = self.dark_mode;
            self.history.save();
        }
    }

    pub fn clear_history(&mut self) {
        if self.persist_history {
            self.history.clear();
        } else {
            self.history.recent_hosts = vec![self.history.last_host.clone()];
            self.history.runs.clear();
        }
    }

    pub fn push_log(&mut self, line: String) {
        if self.logs.len() >= MAX_LOG_LINES {
            self.logs.drain(..50);
        }
        self.logs.push(line);
    }

    pub fn start_or_stop(&mut self, _tx: &mut Tx) {
        if self.status.is_active() {
            if let Some(token) = self.active_cancel.take() {
                token.cancel();
            }
            self.status = RunStatus::Stopping;
            self.status_message = "Stopping test".into();
            return;
        }

        let cfg = self.build_config();
        if let Err(err) = cfg.validate() {
            self.status = RunStatus::Error;
            let msg = err.to_string();
            self.error_banner = Some(msg.clone());
            self.status_message = msg;
            return;
        }

        let custom = self.custom_iperf_path.text.trim().to_string();
        let custom_bin = if custom.is_empty() {
            None
        } else {
            let Some(pb) = resolve_iperf3_binary(Some(&custom)) else {
                self.status = RunStatus::Error;
                let msg = "Custom iperf3 binary not found in path or PATH".to_string();
                self.error_banner = Some(msg.clone());
                self.status_message = msg;
                return;
            };
            Some(pb)
        };

        if let Mode::Client { ref host } = cfg.mode {
            if self.persist_history {
                self.history.record_host(host, cfg.port);
            } else {
                let h = host.trim().to_string();
                if !h.is_empty() {
                    self.history.last_host = h.clone();
                    self.history.last_port = cfg.port;
                    self.history.recent_hosts.retain(|x| x != &h);
                    self.history.recent_hosts.insert(0, h);
                    self.history.recent_hosts.truncate(10);
                }
            }
        }

        let args = cfg.to_cli_args();
        self.active_run_cfg = Some(cfg.clone());
        self.status = if self.is_server {
            RunStatus::Listening
        } else {
            RunStatus::Running
        };
        self.live_mbps = 0.0;
        self.avg_mbps = 0.0;
        self.peak_mbps = 0.0;
        self.samples_mbps.clear();
        self.sample_labels.clear();
        self.report_samples.clear();
        self.chart_hover = None;
        self.last_report = None;
        self.error_banner = None;
        self.logs.clear();
        self.status_message = if self.is_server {
            format!("Listening on port {}", cfg.port)
        } else {
            "Streaming telemetry".into()
        };

        match cfg.protocol {
            Protocol::Udp { .. } => {
                self.retransmits = None;
                self.jitter_ms = Some(0.0);
                self.loss_percent = Some(0.0);
            }
            _ => {
                self.retransmits = Some(0);
                self.jitter_ms = None;
                self.loss_percent = None;
            }
        }
        self.verdict = HealthVerdict {
            overall: HealthStatus::Unknown,
            retransmits_status: HealthStatus::Unknown,
            jitter_status: HealthStatus::Unknown,
            loss_status: HealthStatus::Unknown,
            summary_line: self.status_message.clone(),
        };

        let token = CancellationToken::new();
        self.active_cancel = Some(token.clone());

        let Some(handle) = self.app_handle.clone() else {
            // Headless unit test without window handle: stay cleanly ready.
            return;
        };

        let (msg_tx, mut msg_rx) = mpsc::channel::<TelemetryMsg>(128);
        let rt_handle = self.tokio_rt.handle().clone();

        let engine_tx = msg_tx.clone();
        let engine_cancel = token.clone();
        rt_handle.spawn(async move {
            match custom_bin {
                Some(bin) => {
                    if let Err(e) = run_iperf(bin, args, engine_tx.clone(), engine_cancel).await {
                        let _ = engine_tx
                            .send(TelemetryMsg::ErrorLog(format!("Spawn error: {e}")))
                            .await;
                        let _ = engine_tx.send(TelemetryMsg::Exited(Some(1))).await;
                    }
                }
                None => {
                    let _ = run_native(cfg, engine_tx, engine_cancel).await;
                }
            }
        });

        rt_handle.spawn(async move {
            while let Some(msg) = msg_rx.recv().await {
                let is_exit = matches!(msg, TelemetryMsg::Exited(_));
                handle.update(move |s, _tx| {
                    s.apply_telemetry(msg);
                });
                if is_exit {
                    break;
                }
            }
        });
    }

    pub fn apply_telemetry(&mut self, msg: TelemetryMsg) {
        match msg {
            TelemetryMsg::Event(IperfEvent::Interval(iv)) => {
                if let Some(sum) = iv.sum {
                    let mbps = sum.bits_per_second / 1_000_000.0;
                    self.live_mbps = mbps;
                    if mbps > self.peak_mbps {
                        self.peak_mbps = mbps;
                    }
                    self.samples_mbps.push(mbps as f32);
                    self.sample_labels.push(format!("{:.1}s", sum.end));
                    self.avg_mbps = self.samples_mbps.iter().map(|&v| v as f64).sum::<f64>()
                        / self.samples_mbps.len().max(1) as f64;
                    self.report_samples.push(IntervalSample {
                        start_sec: sum.start,
                        end_sec: sum.end,
                        mbps,
                        retransmits: sum.retransmits,
                        jitter_ms: sum.jitter_ms,
                        loss_percent: sum.lost_percent,
                        omitted: sum.omitted.unwrap_or(false),
                    });
                    if sum.retransmits.is_some() {
                        self.retransmits = sum.retransmits;
                    }
                    if sum.jitter_ms.is_some() {
                        self.jitter_ms = sum.jitter_ms;
                    }
                    if sum.lost_percent.is_some() {
                        self.loss_percent = sum.lost_percent;
                    }
                    self.verdict =
                        build_verdict(sum.retransmits, sum.jitter_ms, sum.lost_percent);
                    self.status_message = self.verdict.summary_line.clone();
                }
            }
            TelemetryMsg::Event(IperfEvent::End(end)) => {
                let summary_tick = end.sum_received.or(end.sum_sent).or(end.sum);
                if let Some(sum) = summary_tick {
                    let mbps = sum.bits_per_second / 1_000_000.0;
                    self.live_mbps = mbps;
                    self.avg_mbps = mbps;
                    if mbps > self.peak_mbps {
                        self.peak_mbps = mbps;
                    }
                    if sum.retransmits.is_some() {
                        self.retransmits = sum.retransmits;
                    }
                    if sum.jitter_ms.is_some() {
                        self.jitter_ms = sum.jitter_ms;
                    }
                    if sum.lost_percent.is_some() {
                        self.loss_percent = sum.lost_percent;
                    }
                    self.verdict =
                        build_verdict(sum.retransmits, sum.jitter_ms, sum.lost_percent);
                    self.status_message = self.verdict.summary_line.clone();
                    let cfg = self
                        .active_run_cfg
                        .clone()
                        .unwrap_or_else(|| self.build_config());
                    let report = SessionReport::from_session(
                        &cfg,
                        mbps,
                        self.peak_mbps,
                        self.retransmits,
                        self.jitter_ms,
                        self.loss_percent,
                        &self.verdict,
                        self.report_samples.clone(),
                    );
                    let run = RunRecord {
                        timestamp_unix: report.timestamp_unix,
                        host: report.target.clone(),
                        port: report.port,
                        protocol: report.protocol_label.clone(),
                        avg_mbps: report.avg_mbps,
                        peak_mbps: report.peak_mbps,
                        health_label: report.health_label.clone(),
                    };
                    if self.persist_history {
                        self.history.record_run(run);
                    } else {
                        self.history.runs.insert(0, run);
                        self.history.runs.truncate(30);
                    }
                    self.last_report = Some(report);
                }
            }
            TelemetryMsg::Event(IperfEvent::Start(start)) => {
                if let Some(ep) = start.connecting_to {
                    self.push_log(format!("Connected to {}:{}", ep.host, ep.port));
                }
            }
            TelemetryMsg::RawLog(line) => {
                self.push_log(line);
            }
            TelemetryMsg::ErrorLog(line) => {
                self.error_banner = Some(line.clone());
                self.status_message = line.clone();
                self.push_log(format!("error: {line}"));
            }
            TelemetryMsg::Exited(code) => {
                self.active_cancel = None;
                if self.last_report.is_none() && !self.report_samples.is_empty() {
                    let avg = self.samples_mbps.iter().map(|&v| v as f64).sum::<f64>()
                        / self.samples_mbps.len().max(1) as f64;
                    let last = self.report_samples.last().unwrap();
                    let verdict =
                        build_verdict(last.retransmits, last.jitter_ms, last.loss_percent);
                    let cfg = self
                        .active_run_cfg
                        .clone()
                        .unwrap_or_else(|| self.build_config());
                    self.last_report = Some(SessionReport::from_session(
                        &cfg,
                        avg,
                        self.peak_mbps.max(avg),
                        last.retransmits,
                        last.jitter_ms,
                        last.loss_percent,
                        &verdict,
                        self.report_samples.clone(),
                    ));
                }
                self.status = if code == Some(0) {
                    RunStatus::Complete
                } else {
                    RunStatus::Error
                };
            }
        }
    }

    pub fn export_report(&mut self, ext: &'static str) {
        let Some(report) = self.last_report.clone() else {
            self.status_message = "Run a test first before exporting".into();
            return;
        };
        let Some(handle) = self.app_handle.clone() else {
            return;
        };

        std::thread::spawn(move || {
            let filter_name = match ext {
                "pdf" => "PDF Report",
                "csv" => "CSV Data",
                _ => "Text Report",
            };
            let default_name = format!("pulse-report.{ext}");
            let Some(path) = rfd::FileDialog::new()
                .add_filter(filter_name, &[ext])
                .set_file_name(&default_name)
                .save_file()
            else {
                return;
            };
            let res = match ext {
                "pdf" => std::fs::write(&path, report.to_pdf()),
                "csv" => std::fs::write(&path, report.to_csv()),
                _ => std::fs::write(&path, report.to_text()),
            };
            handle.update(move |s, _| match res {
                Ok(()) => {
                    s.error_banner = None;
                    s.status_message = format!("Exported {}", path.display());
                }
                Err(e) => {
                    s.error_banner = Some(format!("Export failed: {e}"));
                }
            });
        });
    }
}

//! Application state, configuration mapping, async engine bridges, and history persistence.

use std::net::IpAddr;
use std::sync::Arc;

use pulse_core::config::{
    CongestionAlgo, Direction, Mode, Preset, Protocol, StopCondition, TestConfig,
};
use pulse_core::doctor::{run_diagnostics, DoctorReport};
use pulse_core::engine::run_native;
use pulse_core::health::{build_verdict, HealthStatus, HealthVerdict};
use pulse_core::history::{AppHistory, RunRecord};
use pulse_core::internet::{
    bufferbloat_grade, fetch_network_meta, run_internet_test, InternetEvent, InternetOptions,
    InternetPhase, NetworkMeta, SIZE_PRESETS,
};
use pulse_core::parser::{IperfEvent, TelemetryMsg};
use pulse_core::report::{IntervalSample, SessionReport};
use pulse_core::runner::{resolve_iperf3_binary, run_iperf};
use pulse_core::servers::{
    builtin_servers, default_servers_cache_path, load_server_catalog, ServerSpec,
};
use rune::{AppHandle, ColorScheme, TextEdit, Tx};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppMode {
    Internet,
    Client,
    Server,
}

impl AppMode {
    pub fn index(self) -> usize {
        match self {
            Self::Internet => 0,
            Self::Client => 1,
            Self::Server => 2,
        }
    }

    pub fn from_index(i: usize) -> Self {
        match i {
            1 => Self::Client,
            2 => Self::Server,
            _ => Self::Internet,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavTab {
    Monitor,
    Parameters,
    History,
    Diagnostics,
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
    pub privacy_mode: bool,

    pub mode: AppMode,
    pub host: TextEdit,
    pub port: TextEdit,
    pub active_preset: Option<Preset>,

    // Internet speed test state
    pub servers: Vec<ServerSpec>,
    pub selected_server_idx: usize,
    pub internet_preset_idx: usize,
    pub internet_duration: TextEdit,
    pub internet_streams: TextEdit,
    pub internet_max_mb: TextEdit,
    pub expected_edge: TextEdit,
    pub net_meta: NetworkMeta,
    pub internet_phase: InternetPhase,
    pub internet_progress: f32,
    pub down_mbps: f64,
    pub up_mbps: f64,
    pub ping_ms: Option<f64>,
    pub ping_min_ms: Option<f64>,
    pub ping_max_ms: Option<f64>,
    pub down_loaded_ms: Option<f64>,
    pub up_loaded_ms: Option<f64>,
    pub loss_source: Option<String>,
    pub down_samples: Vec<f32>,
    pub up_samples: Vec<f32>,

    // Diagnostics state
    pub doctor_report: Option<DoctorReport>,
    pub doctor_running: bool,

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
        let servers = builtin_servers();
        let selected_server_idx = servers
            .iter()
            .position(|s| s.id == history.last_server_id)
            .unwrap_or(0);
        let std_preset = SIZE_PRESETS[1];

        Self {
            app_handle: None,
            tokio_rt: Arc::new(rt),
            active_cancel: None,
            persist_history,
            dark_mode: history.dark_mode,
            privacy_mode: history.privacy_mode,
            host: make_edit(&history.last_host),
            port: make_edit(&history.last_port.to_string()),
            history,
            last_report: None,
            tab: NavTab::Monitor,
            graph_mode: false,
            chart_hover: None,
            mode: AppMode::Internet,
            active_preset: Some(Preset::MaxSpeed),
            servers,
            selected_server_idx,
            internet_preset_idx: 1,
            internet_duration: make_edit(&std_preset.duration_secs.to_string()),
            internet_streams: TextEdit::default(),
            internet_max_mb: make_edit(&(std_preset.down_bytes / 1_000_000).to_string()),
            expected_edge: TextEdit::default(),
            net_meta: NetworkMeta::default(),
            internet_phase: InternetPhase::Idle,
            internet_progress: 0.0,
            down_mbps: 0.0,
            up_mbps: 0.0,
            ping_ms: None,
            ping_min_ms: None,
            ping_max_ms: None,
            down_loaded_ms: None,
            up_loaded_ms: None,
            loss_source: None,
            down_samples: Vec::new(),
            up_samples: Vec::new(),
            doctor_report: None,
            doctor_running: false,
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

    pub fn spawn_startup_tasks(&self) {
        let Some(handle) = self.app_handle.clone() else {
            return;
        };
        let rt_handle = self.tokio_rt.handle().clone();
        let h_meta = handle.clone();
        rt_handle.spawn(async move {
            if let Ok(meta) = tokio::task::spawn_blocking(fetch_network_meta).await {
                h_meta.update(move |s, _| {
                    s.net_meta = meta;
                });
            }
        });
        let h_srv = handle;
        rt_handle.spawn(async move {
            if let Ok(catalog) = tokio::task::spawn_blocking(|| {
                load_server_catalog(&default_servers_cache_path(), true)
            })
            .await
            {
                h_srv.update(move |s, _| {
                    let cur_id = s.selected_server().id.clone();
                    s.servers = catalog;
                    s.selected_server_idx = s
                        .servers
                        .iter()
                        .position(|srv| srv.id == cur_id)
                        .unwrap_or(0);
                });
            }
        });
    }

    pub fn selected_server(&self) -> &ServerSpec {
        &self.servers[self.selected_server_idx.min(self.servers.len().saturating_sub(1))]
    }

    pub fn visible_meta(&self) -> NetworkMeta {
        if self.privacy_mode {
            self.net_meta.redacted()
        } else {
            self.net_meta.clone()
        }
    }

    pub fn build_internet_options(&self) -> InternetOptions {
        let preset = SIZE_PRESETS[self.internet_preset_idx.min(SIZE_PRESETS.len() - 1)];
        let duration_secs = self
            .internet_duration
            .text
            .trim()
            .parse::<u64>()
            .unwrap_or(preset.duration_secs)
            .clamp(2, 60);
        let streams = self
            .internet_streams
            .text
            .trim()
            .parse::<usize>()
            .ok()
            .map(|n| n.clamp(1, 16));
        let cap_mb = self
            .internet_max_mb
            .text
            .trim()
            .parse::<u64>()
            .unwrap_or(preset.down_bytes / 1_000_000)
            .clamp(10, 10_000);
        InternetOptions {
            duration_secs,
            streams,
            max_down_bytes: cap_mb * 1_000_000,
            max_up_bytes: (cap_mb / 2).max(10) * 1_000_000,
        }
    }

    pub fn apply_internet_preset(&mut self, idx: usize) {
        if self.status.is_active() {
            return;
        }
        let idx = idx.min(SIZE_PRESETS.len() - 1);
        let p = SIZE_PRESETS[idx];
        self.internet_preset_idx = idx;
        set_edit(&mut self.internet_duration, &p.duration_secs.to_string());
        set_edit(&mut self.internet_max_mb, &(p.down_bytes / 1_000_000).to_string());
        self.error_banner = None;
    }

    pub fn select_server(&mut self, idx: usize) {
        if self.status.is_active() || idx >= self.servers.len() {
            return;
        }
        self.selected_server_idx = idx;
        let id = self.servers[idx].id.clone();
        if self.persist_history {
            self.history.last_server_id = id;
            self.history.save();
        }
    }

    pub fn toggle_privacy(&mut self) {
        self.privacy_mode = !self.privacy_mode;
        if self.persist_history {
            self.history.privacy_mode = self.privacy_mode;
            self.history.save();
        }
    }

    pub fn run_doctor(&mut self) {
        if self.doctor_running {
            return;
        }
        let Some(handle) = self.app_handle.clone() else {
            return;
        };
        self.doctor_running = true;
        self.tokio_rt.handle().spawn(async move {
            let rep = tokio::task::spawn_blocking(|| run_diagnostics(false)).await;
            handle.update(move |s, _| {
                s.doctor_running = false;
                if let Ok(r) = rep {
                    s.doctor_report = Some(r);
                }
            });
        });
    }

    pub fn build_config(&self) -> TestConfig {
        let port = self.port.text.trim().parse::<u16>().unwrap_or(5201);
        let mode = if self.mode == AppMode::Server {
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
        if self.mode == AppMode::Internet {
            return match self.internet_phase {
                InternetPhase::Latency => "Latency",
                InternetPhase::Upload => "Upload",
                _ => "Download",
            };
        }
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

    pub fn bufferbloat(&self) -> &'static str {
        match self.ping_ms {
            Some(idle) => bufferbloat_grade(idle, self.down_loaded_ms.or(self.up_loaded_ms)),
            None => "—",
        }
    }

    /// Signature telemetry strip line shown above the stage.
    pub fn telemetry_summary_line(&self) -> String {
        if self.mode == AppMode::Internet {
            let meta = self.visible_meta();
            let mut parts = vec![meta.isp_display(), meta.colo_display, meta.iface_summary];
            if !meta.vpn_name.is_empty() {
                parts.push(format!("VPN: {}", meta.vpn_name));
            }
            return parts.join(" · ");
        }
        let port = self.port.text.trim();
        let port = if port.is_empty() { "5201" } else { port };
        if self.mode == AppMode::Server {
            let mode = if self.server_one_off { "One-off" } else { "Continuous" };
            format!("Server · {mode} · Port {port}")
        } else {
            let streams = self.parallel_streams.text.trim().parse::<u8>().unwrap_or(1);
            let s_word = if streams == 1 { "stream" } else { "streams" };
            let host = if self.privacy_mode {
                "redacted"
            } else {
                let h = self.host.text.trim();
                if h.is_empty() { "no host" } else { h }
            };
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

        if self.mode == AppMode::Internet {
            self.start_internet_test();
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
        self.status = if self.mode == AppMode::Server {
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
        self.status_message = if self.mode == AppMode::Server {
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

    fn start_internet_test(&mut self) {
        let server = self.selected_server().clone();
        let opts = self.build_internet_options();
        self.status = RunStatus::Running;
        self.internet_phase = InternetPhase::Latency;
        self.internet_progress = 0.04;
        self.live_mbps = 0.0;
        self.avg_mbps = 0.0;
        self.peak_mbps = 0.0;
        self.down_mbps = 0.0;
        self.up_mbps = 0.0;
        self.ping_ms = None;
        self.ping_min_ms = None;
        self.ping_max_ms = None;
        self.down_loaded_ms = None;
        self.up_loaded_ms = None;
        self.jitter_ms = None;
        self.loss_percent = None;
        self.loss_source = None;
        self.down_samples.clear();
        self.up_samples.clear();
        self.sample_labels.clear();
        self.chart_hover = None;
        self.last_report = None;
        self.error_banner = None;
        self.logs.clear();
        self.status_message = "Preparing internet speed test".into();

        let token = CancellationToken::new();
        self.active_cancel = Some(token.clone());

        let Some(handle) = self.app_handle.clone() else {
            return;
        };

        let (ev_tx, mut ev_rx) = mpsc::channel::<InternetEvent>(128);
        let rt_handle = self.tokio_rt.handle().clone();
        rt_handle.spawn(run_internet_test(server, opts, ev_tx, token));
        rt_handle.spawn(async move {
            while let Some(ev) = ev_rx.recv().await {
                let done = matches!(ev, InternetEvent::Complete(_) | InternetEvent::Error(_));
                handle.update(move |s, _| s.apply_internet_event(ev));
                if done {
                    break;
                }
            }
        });
    }

    pub fn apply_internet_event(&mut self, ev: InternetEvent) {
        match ev {
            InternetEvent::Meta(meta) => {
                self.net_meta = meta;
            }
            InternetEvent::Phase(phase, progress, msg) => {
                self.internet_phase = phase;
                self.internet_progress = progress;
                self.status_message = msg;
            }
            InternetEvent::Latency {
                ping_ms,
                min_ms,
                max_ms,
                jitter_ms,
                loss_pct,
                loss_source,
            } => {
                self.ping_ms = Some(ping_ms);
                self.ping_min_ms = Some(min_ms);
                self.ping_max_ms = Some(max_ms);
                self.jitter_ms = Some(jitter_ms);
                self.loss_percent = Some(loss_pct);
                self.loss_source = Some(loss_source);
                self.verdict = build_verdict(None, Some(jitter_ms), Some(loss_pct));
            }
            InternetEvent::DownloadTick {
                mbps,
                inst_mbps,
                progress,
                loaded_ms,
            } => {
                self.live_mbps = mbps;
                self.down_mbps = mbps;
                if mbps > self.peak_mbps {
                    self.peak_mbps = mbps;
                }
                self.internet_progress = progress;
                if loaded_ms.is_some() {
                    self.down_loaded_ms = loaded_ms;
                }
                self.down_samples.push(inst_mbps as f32);
                self.sample_labels.push(format!("{:.1}s", self.down_samples.len() as f32 * 0.12));
            }
            InternetEvent::UploadTick {
                mbps,
                inst_mbps,
                progress,
                loaded_ms,
            } => {
                self.live_mbps = mbps;
                self.up_mbps = mbps;
                if mbps > self.peak_mbps {
                    self.peak_mbps = mbps;
                }
                self.internet_progress = progress;
                if loaded_ms.is_some() {
                    self.up_loaded_ms = loaded_ms;
                }
                self.up_samples.push(inst_mbps as f32);
            }
            InternetEvent::Log(line) => self.push_log(line),
            InternetEvent::Complete(res) => {
                self.active_cancel = None;
                self.status = RunStatus::Complete;
                self.internet_phase = InternetPhase::Done;
                self.internet_progress = 1.0;
                self.net_meta = res.meta.clone();
                self.down_mbps = res.down_mbps;
                self.up_mbps = res.up_mbps;
                self.live_mbps = res.down_mbps;
                self.avg_mbps = res.down_mbps;
                self.peak_mbps = res
                    .down_samples
                    .iter()
                    .copied()
                    .fold(res.down_mbps, f64::max);
                self.ping_ms = Some(res.ping_ms);
                self.ping_min_ms = Some(res.ping_min_ms);
                self.ping_max_ms = Some(res.ping_max_ms);
                self.jitter_ms = Some(res.jitter_ms);
                self.loss_percent = Some(res.packet_loss_pct);
                self.loss_source = Some(res.loss_source.clone());
                self.down_loaded_ms = res.down_loaded_ms;
                self.up_loaded_ms = res.up_loaded_ms;
                self.down_samples = res.down_samples.iter().map(|&v| v as f32).collect();
                self.up_samples = res.up_samples.iter().map(|&v| v as f32).collect();
                self.sample_labels = (1..=self.down_samples.len())
                    .map(|i| format!("{:.1}s", i as f32 * 0.12))
                    .collect();
                self.verdict = build_verdict(None, Some(res.jitter_ms), Some(res.packet_loss_pct));
                self.status_message = self.verdict.summary_line.clone();

                let exp = self.expected_edge.text.trim();
                if !exp.is_empty() && !res.meta.colo_code.eq_ignore_ascii_case(exp) {
                    let got = if self.privacy_mode { "redacted" } else { res.meta.colo_code.as_str() };
                    self.push_log(format!("warning: expected edge {}, got {got}", exp.to_ascii_uppercase()));
                }

                let report = SessionReport::from_internet_result(&res, self.privacy_mode);
                let run = RunRecord {
                    timestamp_unix: report.timestamp_unix,
                    host: res.server_name,
                    port: 443,
                    protocol: "Internet".into(),
                    avg_mbps: res.down_mbps,
                    peak_mbps: self.peak_mbps,
                    health_label: report.health_label.clone(),
                    upload_mbps: Some(res.up_mbps),
                    ping_ms: Some(res.ping_ms),
                    down_loaded_ms: res.down_loaded_ms,
                    up_loaded_ms: res.up_loaded_ms,
                };
                if self.persist_history {
                    self.history.record_run(run);
                } else {
                    self.history.runs.insert(0, run);
                    self.history.runs.truncate(30);
                }
                self.last_report = Some(report);
            }
            InternetEvent::Error(err) => {
                self.active_cancel = None;
                self.status = RunStatus::Error;
                self.internet_phase = InternetPhase::Error;
                self.error_banner = Some(err.clone());
                self.status_message = err.clone();
                self.push_log(format!("error: {err}"));
            }
        }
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
                        upload_mbps: None,
                        ping_ms: None,
                        down_loaded_ms: None,
                        up_loaded_ms: None,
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

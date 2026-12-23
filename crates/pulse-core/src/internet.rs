//! Standalone internet speed test engine (latency, ICMP loss, bufferbloat, adaptive multi-stream HTTP).

use std::io::Read;
use std::net::UdpSocket;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::servers::{ProviderKind, ServerSpec, USER_AGENT};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn silent_command(program: &str) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SizePreset {
    pub label: &'static str,
    pub detail: &'static str,
    pub duration_secs: u64,
    pub down_bytes: u64,
    pub up_bytes: u64,
}

pub const SIZE_PRESETS: [SizePreset; 3] = [
    SizePreset {
        label: "Quick (4s)",
        detail: "4s · adaptive · 500 MB cap",
        duration_secs: 4,
        down_bytes: 500_000_000,
        up_bytes: 250_000_000,
    },
    SizePreset {
        label: "Standard (8s)",
        detail: "8s · adaptive · 1 GB cap",
        duration_secs: 8,
        down_bytes: 1_000_000_000,
        up_bytes: 500_000_000,
    },
    SizePreset {
        label: "Extended (12s)",
        detail: "12s · adaptive · 2 GB cap",
        duration_secs: 12,
        down_bytes: 2_000_000_000,
        up_bytes: 1_000_000_000,
    },
];

#[derive(Debug, Clone, Copy)]
pub struct InternetOptions {
    pub duration_secs: u64,
    pub streams: Option<usize>,
    pub max_down_bytes: u64,
    pub max_up_bytes: u64,
}

impl Default for InternetOptions {
    fn default() -> Self {
        let p = SIZE_PRESETS[1];
        Self {
            duration_secs: p.duration_secs,
            streams: None,
            max_down_bytes: p.down_bytes,
            max_up_bytes: p.up_bytes,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InternetPhase {
    Idle,
    Latency,
    Download,
    Upload,
    Done,
    Error,
}

impl InternetPhase {
    pub fn label(self) -> &'static str {
        match self {
            Self::Idle => "Idle",
            Self::Latency => "Latency",
            Self::Download => "Download",
            Self::Upload => "Upload",
            Self::Done => "Complete",
            Self::Error => "Error",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkMeta {
    pub isp: String,
    pub asn: String,
    pub location: String,
    pub public_ip: String,
    pub colo_code: String,
    pub colo_display: String,
    pub edge_server: String,
    pub iface_summary: String,
    pub iface_type: String,
    pub vpn_name: String,
    pub lan_ip: String,
}

impl Default for NetworkMeta {
    fn default() -> Self {
        Self {
            isp: "Detecting ISP".into(),
            asn: String::new(),
            location: "Unknown".into(),
            public_ip: "—".into(),
            colo_code: "—".into(),
            colo_display: "Auto".into(),
            edge_server: "speed.cloudflare.com (Anycast)".into(),
            iface_summary: "Detecting".into(),
            iface_type: "Network".into(),
            vpn_name: String::new(),
            lan_ip: "—".into(),
        }
    }
}

impl NetworkMeta {
    pub fn isp_display(&self) -> String {
        if !self.asn.is_empty() && !self.isp.contains(&self.asn) {
            format!("{} ({})", self.isp, self.asn)
        } else {
            self.isp.clone()
        }
    }

    pub fn redacted(&self) -> Self {
        Self {
            isp: "Redacted".into(),
            asn: String::new(),
            location: "Redacted".into(),
            public_ip: "•••.•••.•••.•••".into(),
            colo_code: "•••".into(),
            colo_display: "Redacted".into(),
            edge_server: self.edge_server.clone(),
            iface_summary: format!("{} (redacted)", self.iface_type),
            iface_type: self.iface_type.clone(),
            vpn_name: if self.vpn_name.is_empty() {
                String::new()
            } else {
                "Redacted".into()
            },
            lan_ip: "•••.•••.•••.•••".into(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct InternetResult {
    pub server_id: String,
    pub server_name: String,
    pub ping_ms: f64,
    pub ping_min_ms: f64,
    pub ping_max_ms: f64,
    pub jitter_ms: f64,
    pub packet_loss_pct: f64,
    pub loss_source: String,
    pub down_mbps: f64,
    pub up_mbps: f64,
    pub down_loaded_ms: Option<f64>,
    pub up_loaded_ms: Option<f64>,
    pub down_streams: usize,
    pub up_streams: usize,
    pub down_mb: f64,
    pub up_mb: f64,
    pub down_samples: Vec<f64>,
    pub up_samples: Vec<f64>,
    pub meta: NetworkMeta,
}

#[derive(Debug, Clone)]
pub enum InternetEvent {
    Meta(NetworkMeta),
    Phase(InternetPhase, f32, String),
    Latency {
        ping_ms: f64,
        min_ms: f64,
        max_ms: f64,
        jitter_ms: f64,
        loss_pct: f64,
        loss_source: String,
    },
    DownloadTick {
        mbps: f64,
        inst_mbps: f64,
        progress: f32,
        loaded_ms: Option<f64>,
    },
    UploadTick {
        mbps: f64,
        inst_mbps: f64,
        progress: f32,
        loaded_ms: Option<f64>,
    },
    Log(String),
    Complete(InternetResult),
    Error(String),
}

pub fn bufferbloat_grade(idle_ms: f64, loaded_ms: Option<f64>) -> &'static str {
    let Some(loaded) = loaded_ms else {
        return "—";
    };
    let delta = (loaded - idle_ms).max(0.0);
    if delta <= 5.0 {
        "A+"
    } else if delta <= 15.0 {
        "A"
    } else if delta <= 30.0 {
        "B"
    } else if delta <= 60.0 {
        "C"
    } else if delta <= 120.0 {
        "D"
    } else {
        "F"
    }
}

pub fn check_expected_edge(expected: Option<&str>, actual_colo: &str) -> (Option<String>, Option<bool>) {
    let Some(exp_raw) = expected else {
        return (None, None);
    };
    let exp = exp_raw.trim().to_ascii_uppercase();
    if exp.is_empty() {
        return (None, None);
    }
    let act = actual_colo.trim().to_ascii_uppercase();
    if act.is_empty() || act == "—" || act == "--" || act == "UNKNOWN" {
        return (Some(exp), Some(false));
    }
    (Some(exp.clone()), Some(act == exp))
}

fn build_agent(timeout_secs: u64) -> ureq::Agent {
    let t = Duration::from_secs(timeout_secs);
    ureq::AgentBuilder::new()
        .timeout_connect(t)
        .timeout_read(t)
        .timeout_write(t)
        .user_agent(USER_AGENT)
        .build()
}

fn apply_cf_headers(req: ureq::Request) -> ureq::Request {
    req.set("Accept", "*/*")
        .set("Accept-Language", "en-US,en;q=0.9")
        .set("Origin", "https://speed.cloudflare.com")
        .set("Referer", "https://speed.cloudflare.com/")
        .set("Cache-Control", "no-cache")
}

pub fn fetch_network_meta() -> NetworkMeta {
    let (iface_summary, iface_type, vpn_name, lan_ip) = detect_local_interface();
    let mut meta = NetworkMeta {
        iface_summary,
        iface_type,
        vpn_name,
        lan_ip,
        ..NetworkMeta::default()
    };

    let agent = build_agent(6);
    if let Ok(resp) = apply_cf_headers(agent.get("https://speed.cloudflare.com/meta")).call() {
        if resp.status() == 200 {
            if let Ok(data) = resp.into_json::<serde_json::Value>() {
                let asn = data
                    .get("asn")
                    .and_then(|v| {
                        v.as_u64()
                            .map(|n| format!("AS{n}"))
                            .or_else(|| v.as_str().map(|s| format!("AS{s}")))
                    })
                    .unwrap_or_default();
                let isp = data
                    .get("asOrganization")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .unwrap_or_else(|| {
                        if asn.is_empty() {
                            "Unknown ISP".into()
                        } else {
                            asn.clone()
                        }
                    });
                let loc: Vec<&str> = ["city", "region", "country"]
                    .iter()
                    .filter_map(|k| data.get(*k).and_then(|v| v.as_str()))
                    .filter(|s| !s.is_empty())
                    .collect();
                let (colo_code, colo_display) = parse_colo_info(data.get("colo"));
                meta.isp = isp;
                meta.asn = asn;
                meta.location = if loc.is_empty() {
                    "Unknown".into()
                } else {
                    loc.join(", ")
                };
                meta.public_ip = data
                    .get("clientIp")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Unknown")
                    .to_string();
                meta.colo_code = colo_code;
                meta.colo_display = colo_display;
                meta.edge_server = "speed.cloudflare.com (Anycast)".into();
                return meta;
            }
        }
    }

    if let Ok(resp) = agent.get("https://ipinfo.io/json").call() {
        if resp.status() == 200 {
            if let Ok(data) = resp.into_json::<serde_json::Value>() {
                let org = data.get("org").and_then(|v| v.as_str()).unwrap_or("Unknown ISP");
                let (asn, isp) = if org.starts_with("AS") && org.contains(' ') {
                    let mut p = org.splitn(2, ' ');
                    (
                        p.next().unwrap_or("").to_string(),
                        p.next().unwrap_or(org).to_string(),
                    )
                } else {
                    (String::new(), org.to_string())
                };
                let loc: Vec<&str> = ["city", "region", "country"]
                    .iter()
                    .filter_map(|k| data.get(*k).and_then(|v| v.as_str()))
                    .filter(|s| !s.is_empty())
                    .collect();
                meta.isp = isp;
                meta.asn = asn;
                meta.location = if loc.is_empty() {
                    "Unknown".into()
                } else {
                    loc.join(", ")
                };
                meta.public_ip = data
                    .get("ip")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Unknown")
                    .to_string();
                meta.colo_code = "Fallback".into();
                meta.colo_display = "Fallback (ipinfo.io)".into();
                return meta;
            }
        }
    }

    meta.isp = "Unavailable".into();
    meta
}

pub async fn run_internet_test(
    server: ServerSpec,
    opts: InternetOptions,
    tx: mpsc::Sender<InternetEvent>,
    cancel: CancellationToken,
) {
    let tx_err = tx.clone();
    let res = tokio::task::spawn_blocking(move || run_blocking(server, opts, tx, cancel)).await;
    if let Err(e) = res {
        let _ = tx_err.send(InternetEvent::Error(format!("Worker error: {e}"))).await;
    }
}

fn send(tx: &mpsc::Sender<InternetEvent>, ev: InternetEvent) {
    let _ = tx.blocking_send(ev);
}

fn run_blocking(
    server: ServerSpec,
    opts: InternetOptions,
    tx: mpsc::Sender<InternetEvent>,
    cancel: CancellationToken,
) {
    let mut meta = fetch_network_meta();
    if !server.is_cloudflare() {
        meta.edge_server = server.edge_label();
        meta.colo_code = server.country.clone();
        meta.colo_display = format!("{} ({})", server.country, server.location);
    }
    send(&tx, InternetEvent::Meta(meta.clone()));
    send(
        &tx,
        InternetEvent::Log(format!("Selected server: {} ({})", server.name, server.host)),
    );

    let outcome = match execute_server_test(&server, opts, &mut meta, &tx, &cancel) {
        Ok(r) => Ok(r),
        Err(err) if err == "cancelled" => Err(err),
        Err(err) if server.is_cloudflare() && err.contains("403") => {
            send(
                &tx,
                InternetEvent::Log("Cloudflare returned HTTP 403; falling back to Hetzner Nuremberg".into()),
            );
            let fallback = ServerSpec {
                id: "hetzner-nbg1".into(),
                name: "Hetzner Nuremberg (Fallback)".into(),
                country: "DE".into(),
                location: "Nuremberg, DE".into(),
                provider: ProviderKind::StaticHttp,
                host: "nbg1-speed.hetzner.com".into(),
                ping_url: "https://nbg1-speed.hetzner.com/100MB.bin".into(),
                down_url: "https://nbg1-speed.hetzner.com/100MB.bin".into(),
                up_url: "https://postman-echo.com/post".into(),
            };
            meta.edge_server = fallback.edge_label();
            meta.colo_code = fallback.country.clone();
            meta.colo_display = format!("{} ({})", fallback.country, fallback.location);
            send(&tx, InternetEvent::Meta(meta.clone()));
            execute_server_test(&fallback, opts, &mut meta, &tx, &cancel)
        }
        Err(err) => Err(err),
    };

    match outcome {
        Ok(res) => {
            send(
                &tx,
                InternetEvent::Log(format!(
                    "Done: {:.1} Mbps down, {:.1} Mbps up, {:.1} ms ping, {:.1}% loss ({})",
                    res.down_mbps, res.up_mbps, res.ping_ms, res.packet_loss_pct, res.loss_source
                )),
            );
            send(&tx, InternetEvent::Complete(res));
        }
        Err(err) => {
            if err != "cancelled" {
                send(&tx, InternetEvent::Error(err));
            }
        }
    }
}

fn execute_server_test(
    server: &ServerSpec,
    opts: InternetOptions,
    meta: &mut NetworkMeta,
    tx: &mpsc::Sender<InternetEvent>,
    cancel: &CancellationToken,
) -> Result<InternetResult, String> {
    let agent = build_agent(8);
    let ping_agent = build_agent(2);
    let do_ping = |ag: &ureq::Agent| -> Result<Option<String>, String> {
        let req = match server.provider {
            ProviderKind::Cloudflare => apply_cf_headers(ag.get(&server.ping_url)),
            ProviderKind::LibreSpeed => ag.get(&server.ping_url).set("User-Agent", USER_AGENT),
            ProviderKind::StaticHttp => ag.head(&server.ping_url).set("User-Agent", USER_AGENT),
        };
        let resp = req.call().map_err(|e| match e {
            ureq::Error::Status(code, _) => format!("HTTP {code}"),
            other => other.to_string(),
        })?;
        let ray = resp.header("cf-ray").map(str::to_string);
        let _ = std::io::copy(&mut resp.into_reader(), &mut std::io::sink());
        Ok(ray)
    };

    send(
        tx,
        InternetEvent::Phase(InternetPhase::Latency, 0.08, "Measuring idle latency".into()),
    );
    if let Some(ray) = do_ping(&agent)? {
        if server.is_cloudflare() {
            if let Some((code, disp)) = parse_cf_ray_colo(&ray) {
                meta.colo_code = code;
                meta.colo_display = disp;
                send(tx, InternetEvent::Meta(meta.clone()));
            }
        }
    }

    let mut pings = Vec::with_capacity(10);
    let mut failed = 0usize;
    let mut last_err = None;
    for i in 0..10 {
        if cancel.is_cancelled() {
            return Err("cancelled".into());
        }
        let t0 = Instant::now();
        match do_ping(&ping_agent) {
            Ok(_) => {
                pings.push(t0.elapsed().as_secs_f64() * 1000.0);
                if let Some((med, min, max, jit, loss)) = compute_latency_stats(&pings, failed) {
                    send(
                        tx,
                        InternetEvent::Latency {
                            ping_ms: med,
                            min_ms: min,
                            max_ms: max,
                            jitter_ms: jit,
                            loss_pct: loss,
                            loss_source: "HTTP".into(),
                        },
                    );
                }
            }
            Err(e) if e.contains("403") => return Err(e),
            Err(e) => {
                failed += 1;
                last_err = Some(e);
            }
        }
        send(
            tx,
            InternetEvent::Phase(
                InternetPhase::Latency,
                0.10 + (i as f32 + 1.0) * 0.016,
                "Measuring idle latency".into(),
            ),
        );
    }

    let Some((ping_ms, ping_min_ms, ping_max_ms, jitter_ms, http_loss)) =
        compute_latency_stats(&pings, failed)
    else {
        return Err(last_err.unwrap_or_else(|| "All latency probes failed".into()));
    };

    if cancel.is_cancelled() {
        return Err("cancelled".into());
    }
    send(
        tx,
        InternetEvent::Phase(InternetPhase::Latency, 0.28, "Measuring ICMP packet loss".into()),
    );
    let (packet_loss_pct, loss_source) = match extract_ping_host(&server.host)
        .and_then(|h| measure_icmp_loss(&h, 10))
    {
        Some(loss) => (loss, "ICMP".to_string()),
        None => (http_loss, "HTTP".to_string()),
    };
    send(
        tx,
        InternetEvent::Latency {
            ping_ms,
            min_ms: ping_min_ms,
            max_ms: ping_max_ms,
            jitter_ms,
            loss_pct: packet_loss_pct,
            loss_source: loss_source.clone(),
        },
    );
    send(
        tx,
        InternetEvent::Log(format!(
            "Latency: {ping_ms:.1} ms (min {ping_min_ms:.1}, max {ping_max_ms:.1}), jitter {jitter_ms:.1} ms, loss {packet_loss_pct:.1}% ({loss_source})"
        )),
    );

    let duration_secs = opts.duration_secs.clamp(2, 60);
    send(
        tx,
        InternetEvent::Phase(
            InternetPhase::Download,
            0.30,
            format!("Testing download ({duration_secs}s)"),
        ),
    );
    let down_probe = LoadedLatencyProbe::start(server, cancel.clone());
    let down_res = run_download_phase(server, opts, &down_probe.latest_ms, tx, cancel);
    let down_loaded_ms = down_probe.stop_and_median();
    let (down_mbps, down_mb, down_streams, down_samples) = down_res?;
    send(
        tx,
        InternetEvent::Log(format!(
            "Download: {down_mbps:.2} Mbps ({down_mb:.1} MB, {down_streams} streams)"
        )),
    );

    if cancel.is_cancelled() {
        return Err("cancelled".into());
    }
    send(
        tx,
        InternetEvent::Phase(
            InternetPhase::Upload,
            0.65,
            format!("Testing upload ({duration_secs}s)"),
        ),
    );
    let up_probe = LoadedLatencyProbe::start(server, cancel.clone());
    let up_res = run_upload_phase(server, opts, &up_probe.latest_ms, tx, cancel);
    let up_loaded_ms = up_probe.stop_and_median();
    let (up_mbps, up_mb, up_streams, up_samples) = up_res?;
    send(
        tx,
        InternetEvent::Log(format!(
            "Upload: {up_mbps:.2} Mbps ({up_mb:.1} MB, {up_streams} streams)"
        )),
    );

    Ok(InternetResult {
        server_id: server.id.clone(),
        server_name: server.name.clone(),
        ping_ms,
        ping_min_ms,
        ping_max_ms,
        jitter_ms,
        packet_loss_pct,
        loss_source,
        down_mbps,
        up_mbps,
        down_loaded_ms,
        up_loaded_ms,
        down_streams,
        up_streams,
        down_mb,
        up_mb,
        down_samples,
        up_samples,
        meta: meta.clone(),
    })
}

fn run_download_phase(
    server: &ServerSpec,
    opts: InternetOptions,
    loaded_ms: &Arc<Mutex<Option<f64>>>,
    tx: &mpsc::Sender<InternetEvent>,
    cancel: &CancellationToken,
) -> Result<(f64, f64, usize, Vec<f64>), String> {
    let duration = Duration::from_secs(opts.duration_secs.clamp(2, 60));
    let max_bytes = opts.max_down_bytes.max(1_000_000);
    let initial_streams = opts.streams.unwrap_or(2).clamp(1, 16);

    let total_bytes = Arc::new(AtomicU64::new(0));
    let stop_flag = Arc::new(AtomicBool::new(false));
    let first_byte = Arc::new(AtomicBool::new(false));
    let active_workers = Arc::new(AtomicUsize::new(0));
    let first_err: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));

    let spawn_worker = |handles: &mut Vec<std::thread::JoinHandle<()>>, worker_idx: usize| {
        let srv = server.clone();
        let total = total_bytes.clone();
        let stop = stop_flag.clone();
        let fb = first_byte.clone();
        let active = active_workers.clone();
        let err_slot = first_err.clone();
        let tok = cancel.clone();
        active.fetch_add(1, Ordering::Relaxed);
        handles.push(std::thread::spawn(move || {
            let ag = build_agent(6);
            let mut buf = vec![0u8; 262_144];
            let mut use_range = srv.provider == ProviderKind::StaticHttp;
            let mut range_offset: u64 = (worker_idx as u64) * 25_000_000;

            while !stop.load(Ordering::Relaxed) && !tok.is_cancelled() {
                if total.load(Ordering::Relaxed) >= max_bytes {
                    break;
                }
                let req = match srv.provider {
                    ProviderKind::Cloudflare => {
                        apply_cf_headers(ag.get(&format!("{}?bytes=50000000", srv.down_url)))
                    }
                    ProviderKind::LibreSpeed => {
                        let sep = if srv.down_url.contains('?') { '&' } else { '?' };
                        ag.get(&format!("{}{}ckSize=50", srv.down_url, sep))
                            .set("User-Agent", USER_AGENT)
                    }
                    ProviderKind::StaticHttp => {
                        let mut r = ag.get(&srv.down_url).set("User-Agent", USER_AGENT);
                        if use_range {
                            let end = range_offset + 25_000_000 - 1;
                            r = r.set("Range", &format!("bytes={range_offset}-{end}"));
                        }
                        r
                    }
                };
                match req.call() {
                    Ok(resp) => {
                        if use_range && resp.status() == 200 {
                            use_range = false;
                        } else if use_range {
                            range_offset = (range_offset + 25_000_000) % 100_000_000;
                        }
                        let mut reader = resp.into_reader();
                        loop {
                            if stop.load(Ordering::Relaxed)
                                || tok.is_cancelled()
                                || total.load(Ordering::Relaxed) >= max_bytes
                            {
                                break;
                            }
                            match reader.read(&mut buf) {
                                Ok(0) => break,
                                Ok(n) => {
                                    fb.store(true, Ordering::Relaxed);
                                    total.fetch_add(n as u64, Ordering::Relaxed);
                                }
                                Err(e) => {
                                    if total.load(Ordering::Relaxed) == 0 {
                                        let mut slot = err_slot.lock().unwrap();
                                        if slot.is_none() {
                                            *slot = Some(e.to_string());
                                        }
                                    }
                                    break;
                                }
                            }
                        }
                    }
                    Err(ureq::Error::Status(403, _)) => {
                        let mut slot = err_slot.lock().unwrap();
                        if slot.is_none() {
                            *slot = Some("HTTP 403".into());
                        }
                        break;
                    }
                    Err(e) => {
                        if total.load(Ordering::Relaxed) == 0 {
                            let mut slot = err_slot.lock().unwrap();
                            if slot.is_none() {
                                *slot = Some(format!("Download failed: {e}"));
                            }
                        }
                        break;
                    }
                }
            }
            active.fetch_sub(1, Ordering::Relaxed);
        }));
    };

    let mut handles = Vec::new();
    for idx in 0..initial_streams {
        spawn_worker(&mut handles, idx);
    }

    let wait_t0 = Instant::now();
    while !first_byte.load(Ordering::Relaxed) {
        if cancel.is_cancelled() {
            stop_flag.store(true, Ordering::Relaxed);
            join_with_grace(&active_workers, handles, 350);
            return Err("cancelled".into());
        }
        if active_workers.load(Ordering::Relaxed) == 0 || wait_t0.elapsed() >= Duration::from_secs(8)
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }

    let phase_t0 = Instant::now();
    let mut last_tick = phase_t0;
    let mut last_bytes = 0u64;
    let mut slices = Vec::new();
    let mut samples = Vec::new();
    let mut scaled = opts.streams.is_some();

    loop {
        if cancel.is_cancelled() {
            stop_flag.store(true, Ordering::Relaxed);
            join_with_grace(&active_workers, handles, 350);
            return Err("cancelled".into());
        }
        std::thread::sleep(Duration::from_millis(120));
        let now = Instant::now();
        let elapsed = now.duration_since(phase_t0);
        let elapsed_secs = elapsed.as_secs_f64();
        let dt = now.duration_since(last_tick).as_secs_f64().max(0.001);
        let cur_bytes = total_bytes.load(Ordering::Relaxed);
        let inst_mbps = (cur_bytes.saturating_sub(last_bytes) as f64 * 8.0) / (dt * 1_000_000.0);
        last_tick = now;
        last_bytes = cur_bytes;

        slices.push((elapsed_secs, inst_mbps));
        samples.push(inst_mbps);
        let live_mbps = compute_steady_state_mbps(&slices, cur_bytes, elapsed_secs);
        let frac = (elapsed_secs / duration.as_secs_f64()).min(1.0) as f32;
        send(
            tx,
            InternetEvent::DownloadTick {
                mbps: live_mbps,
                inst_mbps,
                progress: 0.30 + frac * 0.35,
                loaded_ms: *loaded_ms.lock().unwrap(),
            },
        );

        if !scaled && elapsed_secs >= 0.6 {
            scaled = true;
            let target = adaptive_target_streams(live_mbps);
            for idx in handles.len()..target {
                spawn_worker(&mut handles, idx);
            }
        }

        if elapsed >= duration || cur_bytes >= max_bytes || active_workers.load(Ordering::Relaxed) == 0
        {
            break;
        }
    }

    stop_flag.store(true, Ordering::Relaxed);
    let used_streams = handles.len();
    join_with_grace(&active_workers, handles, 350);

    let final_bytes = total_bytes.load(Ordering::Relaxed);
    if final_bytes == 0 {
        let err = first_err
            .lock()
            .unwrap()
            .take()
            .unwrap_or_else(|| "Download failed: 0 bytes received".into());
        return Err(err);
    }
    let total_secs = phase_t0.elapsed().as_secs_f64().max(0.001);
    let mbps = compute_steady_state_mbps(&slices, final_bytes, total_secs);
    Ok((mbps, final_bytes as f64 / 1_000_000.0, used_streams, samples))
}

fn run_upload_phase(
    server: &ServerSpec,
    opts: InternetOptions,
    loaded_ms: &Arc<Mutex<Option<f64>>>,
    tx: &mpsc::Sender<InternetEvent>,
    cancel: &CancellationToken,
) -> Result<(f64, f64, usize, Vec<f64>), String> {
    let is_postman = server.up_url.contains("postman-echo.com");
    let duration = Duration::from_secs(opts.duration_secs.clamp(2, 60));
    let max_bytes = if is_postman {
        opts.max_up_bytes.min(15_000_000)
    } else {
        opts.max_up_bytes.max(1_000_000)
    };
    let initial_streams = if is_postman {
        1
    } else {
        opts.streams.unwrap_or(2).clamp(1, 16)
    };

    let total_bytes = Arc::new(AtomicU64::new(0));
    let stop_flag = Arc::new(AtomicBool::new(false));
    let first_byte = Arc::new(AtomicBool::new(false));
    let active_workers = Arc::new(AtomicUsize::new(0));
    let first_err: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let fill_buf = Arc::new(vec![b'0'; 262_144]);

    let spawn_worker = |handles: &mut Vec<std::thread::JoinHandle<()>>, chunk_bytes: u64| {
        let srv = server.clone();
        let total = total_bytes.clone();
        let stop = stop_flag.clone();
        let fb = first_byte.clone();
        let active = active_workers.clone();
        let err_slot = first_err.clone();
        let fbuf = fill_buf.clone();
        let tok = cancel.clone();
        active.fetch_add(1, Ordering::Relaxed);
        handles.push(std::thread::spawn(move || {
            let ag = build_agent(6);
            while !stop.load(Ordering::Relaxed) && !tok.is_cancelled() {
                let cur = total.load(Ordering::Relaxed);
                if cur >= max_bytes {
                    break;
                }
                let this_chunk = chunk_bytes.min(max_bytes - cur);
                if this_chunk == 0 {
                    break;
                }
                let reader = UploadStreamReader {
                    total: this_chunk,
                    sent: 0,
                    cancel: tok.clone(),
                    shared_bytes: total.clone(),
                    stop_flag: stop.clone(),
                    first_byte: fb.clone(),
                    fill_buf: fbuf.clone(),
                };
                let mut req = match srv.provider {
                    ProviderKind::Cloudflare => apply_cf_headers(ag.post(&srv.up_url)),
                    _ => ag.post(&srv.up_url).set("User-Agent", USER_AGENT),
                };
                req = req
                    .set("Content-Type", "application/octet-stream")
                    .set("Content-Length", &this_chunk.to_string());
                match req.send(reader) {
                    Ok(resp) => {
                        let _ = std::io::copy(&mut resp.into_reader(), &mut std::io::sink());
                    }
                    Err(e) => {
                        if total.load(Ordering::Relaxed) == 0 && !stop.load(Ordering::Relaxed) {
                            let mut slot = err_slot.lock().unwrap();
                            if slot.is_none() {
                                *slot = Some(format!("Upload failed: {e}"));
                            }
                        }
                        break;
                    }
                }
            }
            active.fetch_sub(1, Ordering::Relaxed);
        }));
    };

    let mut handles = Vec::new();
    for _ in 0..initial_streams {
        spawn_worker(&mut handles, 2_000_000);
    }

    let wait_t0 = Instant::now();
    while !first_byte.load(Ordering::Relaxed) {
        if cancel.is_cancelled() {
            stop_flag.store(true, Ordering::Relaxed);
            join_with_grace(&active_workers, handles, 350);
            return Err("cancelled".into());
        }
        if active_workers.load(Ordering::Relaxed) == 0 || wait_t0.elapsed() >= Duration::from_secs(8)
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }

    let phase_t0 = Instant::now();
    let mut last_tick = phase_t0;
    let mut last_bytes = 0u64;
    let mut warmup_mark: Option<(f64, u64)> = None;
    let mut samples = Vec::new();
    let mut scaled = opts.streams.is_some() || is_postman;

    loop {
        if cancel.is_cancelled() {
            stop_flag.store(true, Ordering::Relaxed);
            join_with_grace(&active_workers, handles, 350);
            return Err("cancelled".into());
        }
        std::thread::sleep(Duration::from_millis(120));
        let now = Instant::now();
        let elapsed = now.duration_since(phase_t0);
        let elapsed_secs = elapsed.as_secs_f64();
        let dt = now.duration_since(last_tick).as_secs_f64().max(0.001);
        let cur_bytes = total_bytes.load(Ordering::Relaxed);
        let inst_mbps = (cur_bytes.saturating_sub(last_bytes) as f64 * 8.0) / (dt * 1_000_000.0);
        last_tick = now;
        last_bytes = cur_bytes;
        samples.push(inst_mbps);

        if warmup_mark.is_none() && elapsed_secs >= 1.2 {
            warmup_mark = Some((elapsed_secs, cur_bytes));
        }
        let live_mbps = match warmup_mark {
            Some((wt, wb)) if elapsed_secs - wt >= 0.5 => {
                (cur_bytes.saturating_sub(wb) as f64 * 8.0) / ((elapsed_secs - wt).max(0.001) * 1_000_000.0)
            }
            _ => (cur_bytes as f64 * 8.0) / (elapsed_secs.max(0.001) * 1_000_000.0),
        };
        let frac = (elapsed_secs / duration.as_secs_f64()).min(1.0) as f32;
        send(
            tx,
            InternetEvent::UploadTick {
                mbps: live_mbps,
                inst_mbps,
                progress: 0.65 + frac * 0.34,
                loaded_ms: *loaded_ms.lock().unwrap(),
            },
        );

        if !scaled && elapsed_secs >= 0.6 {
            scaled = true;
            let target = adaptive_target_streams(live_mbps);
            let chunk = if live_mbps >= 100.0 { 4_000_000 } else { 2_000_000 };
            for _ in handles.len()..target {
                spawn_worker(&mut handles, chunk);
            }
        }

        if elapsed >= duration || cur_bytes >= max_bytes || active_workers.load(Ordering::Relaxed) == 0
        {
            break;
        }
    }

    stop_flag.store(true, Ordering::Relaxed);
    let used_streams = handles.len();
    join_with_grace(&active_workers, handles, 350);

    let final_bytes = total_bytes.load(Ordering::Relaxed);
    if final_bytes == 0 {
        let err = first_err
            .lock()
            .unwrap()
            .take()
            .unwrap_or_else(|| "Upload failed: 0 bytes sent".into());
        return Err(err);
    }
    let total_secs = phase_t0.elapsed().as_secs_f64().max(0.001);
    let up_mbps = match warmup_mark {
        Some((wt, wb)) if total_secs - wt >= 1.5 && final_bytes > wb => {
            ((final_bytes - wb) as f64 * 8.0) / ((total_secs - wt).max(0.001) * 1_000_000.0)
        }
        _ => (final_bytes as f64 * 8.0) / (total_secs * 1_000_000.0),
    };
    Ok((up_mbps, final_bytes as f64 / 1_000_000.0, used_streams, samples))
}

struct UploadStreamReader {
    total: u64,
    sent: u64,
    cancel: CancellationToken,
    shared_bytes: Arc<AtomicU64>,
    stop_flag: Arc<AtomicBool>,
    first_byte: Arc<AtomicBool>,
    fill_buf: Arc<Vec<u8>>,
}

impl Read for UploadStreamReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.cancel.is_cancelled() || self.stop_flag.load(Ordering::Relaxed) {
            return Err(std::io::Error::new(std::io::ErrorKind::ConnectionAborted, "stopped"));
        }
        let rem = self.total.saturating_sub(self.sent);
        if rem == 0 {
            return Ok(0);
        }
        let n = (buf.len() as u64).min(rem).min(self.fill_buf.len() as u64) as usize;
        buf[..n].copy_from_slice(&self.fill_buf[..n]);
        self.sent += n as u64;
        self.first_byte.store(true, Ordering::Relaxed);
        self.shared_bytes.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }
}

struct LoadedLatencyProbe {
    stop_flag: Arc<AtomicBool>,
    samples: Arc<Mutex<Vec<f64>>>,
    latest_ms: Arc<Mutex<Option<f64>>>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl LoadedLatencyProbe {
    fn start(server: &ServerSpec, cancel: CancellationToken) -> Self {
        let stop_flag = Arc::new(AtomicBool::new(false));
        let samples = Arc::new(Mutex::new(Vec::new()));
        let latest_ms = Arc::new(Mutex::new(None));

        let stop_bg = stop_flag.clone();
        let samples_bg = samples.clone();
        let latest_bg = latest_ms.clone();
        let ping_url = server.ping_url.clone();
        let provider = server.provider;

        let handle = std::thread::spawn(move || {
            let ag = build_agent(2);
            let warmup = match provider {
                ProviderKind::Cloudflare => apply_cf_headers(ag.get(&ping_url)),
                ProviderKind::LibreSpeed => ag.get(&ping_url).set("User-Agent", USER_AGENT),
                ProviderKind::StaticHttp => ag.head(&ping_url).set("User-Agent", USER_AGENT),
            };
            if let Ok(resp) = warmup.call() {
                let _ = std::io::copy(&mut resp.into_reader(), &mut std::io::sink());
            }

            while !stop_bg.load(Ordering::Relaxed) && !cancel.is_cancelled() {
                let req = match provider {
                    ProviderKind::Cloudflare => apply_cf_headers(ag.get(&ping_url)),
                    ProviderKind::LibreSpeed => ag.get(&ping_url).set("User-Agent", USER_AGENT),
                    ProviderKind::StaticHttp => ag.head(&ping_url).set("User-Agent", USER_AGENT),
                };
                let t0 = Instant::now();
                if let Ok(resp) = req.call() {
                    let _ = std::io::copy(&mut resp.into_reader(), &mut std::io::sink());
                    let ms = t0.elapsed().as_secs_f64() * 1000.0;
                    samples_bg.lock().unwrap().push(ms);
                    *latest_bg.lock().unwrap() = Some(ms);
                }
                std::thread::sleep(Duration::from_millis(250));
            }
        });

        Self {
            stop_flag,
            samples,
            latest_ms,
            handle: Some(handle),
        }
    }

    fn stop_and_median(mut self) -> Option<f64> {
        self.stop_flag.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let deadline = Instant::now() + Duration::from_millis(350);
            while !h.is_finished() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(15));
            }
            if h.is_finished() {
                let _ = h.join();
            }
        }
        let mut vals = self.samples.lock().unwrap().clone();
        if vals.is_empty() {
            return None;
        }
        vals.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        Some(vals[vals.len() / 2])
    }
}

fn join_with_grace(
    active_workers: &AtomicUsize,
    handles: Vec<std::thread::JoinHandle<()>>,
    grace_ms: u64,
) {
    let deadline = Instant::now() + Duration::from_millis(grace_ms);
    while active_workers.load(Ordering::Relaxed) > 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(15));
    }
    for h in handles {
        if h.is_finished() {
            let _ = h.join();
        }
    }
}

pub fn adaptive_target_streams(mbps: f64) -> usize {
    if mbps >= 500.0 {
        8
    } else if mbps >= 100.0 {
        6
    } else if mbps >= 15.0 {
        4
    } else {
        2
    }
}

pub fn compute_steady_state_mbps(slices: &[(f64, f64)], total_bytes: u64, total_secs: f64) -> f64 {
    if total_bytes == 0 || total_secs <= 0.0 {
        return 0.0;
    }
    let steady: Vec<f64> = slices
        .iter()
        .filter(|&&(t, m)| t >= 1.2 && m.is_finite() && m >= 0.0)
        .map(|&(_, m)| m)
        .collect();
    let mut vals = if steady.len() >= 10 {
        steady
    } else {
        let all: Vec<f64> = slices
            .iter()
            .filter(|&&(_, m)| m.is_finite() && m >= 0.0)
            .map(|&(_, m)| m)
            .collect();
        if all.len() >= 6 {
            all
        } else {
            return (total_bytes as f64 * 8.0) / (total_secs.max(0.001) * 1_000_000.0);
        }
    };
    vals.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let trim = vals.len() / 10;
    let slice = &vals[trim..vals.len() - trim];
    if slice.is_empty() {
        return (total_bytes as f64 * 8.0) / (total_secs.max(0.001) * 1_000_000.0);
    }
    slice.iter().sum::<f64>() / slice.len() as f64
}

pub fn compute_latency_stats(samples: &[f64], failed: usize) -> Option<(f64, f64, f64, f64, f64)> {
    if samples.is_empty() {
        return None;
    }
    let total = samples.len() + failed;
    let loss_pct = (failed as f64 / total as f64) * 100.0;
    let jitter = if samples.len() >= 2 {
        samples.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f64>() / (samples.len() - 1) as f64
    } else {
        0.0
    };
    let mut sorted = samples.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    Some((sorted[sorted.len() / 2], sorted[0], sorted[sorted.len() - 1], jitter, loss_pct))
}

fn iata_city(code: &str) -> Option<&'static str> {
    match code {
        "MLE" => Some("Malé, MV"),
        "CMB" => Some("Colombo, LK"),
        "BOM" => Some("Mumbai, IN"),
        "DEL" => Some("New Delhi, IN"),
        "BLR" => Some("Bengaluru, IN"),
        "MAA" => Some("Chennai, IN"),
        "COK" => Some("Kochi, IN"),
        "SIN" => Some("Singapore, SG"),
        "KUL" => Some("Kuala Lumpur, MY"),
        "BKK" => Some("Bangkok, TH"),
        "HKG" => Some("Hong Kong, HK"),
        "NRT" => Some("Tokyo, JP"),
        "ICN" => Some("Seoul, KR"),
        "SYD" => Some("Sydney, AU"),
        "DOH" => Some("Doha, QA"),
        "DXB" => Some("Dubai, AE"),
        "FRA" => Some("Frankfurt, DE"),
        "AMS" => Some("Amsterdam, NL"),
        "LHR" => Some("London, GB"),
        "CDG" => Some("Paris, FR"),
        "ZRH" => Some("Zurich, CH"),
        "IAD" => Some("Ashburn, US"),
        "EWR" => Some("Newark, US"),
        "ORD" => Some("Chicago, US"),
        "DFW" => Some("Dallas, US"),
        "LAX" => Some("Los Angeles, US"),
        "SJC" => Some("San Jose, US"),
        "SEA" => Some("Seattle, US"),
        _ => None,
    }
}

pub fn parse_colo_info(colo_raw: Option<&serde_json::Value>) -> (String, String) {
    let Some(val) = colo_raw else {
        return ("—".into(), "Auto".into());
    };
    if let Some(obj) = val.as_object() {
        let iata = obj
            .get("iata")
            .or_else(|| obj.get("code"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_ascii_uppercase();
        let city = obj.get("city").and_then(|v| v.as_str()).unwrap_or("").trim();
        let cc = obj
            .get("cca2")
            .or_else(|| obj.get("country"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_ascii_uppercase();
        if !iata.is_empty() {
            let disp = if !city.is_empty() && !cc.is_empty() {
                format!("{iata} ({city}, {cc})")
            } else if let Some(m) = iata_city(&iata) {
                format!("{iata} ({m})")
            } else {
                iata.clone()
            };
            return (iata, disp);
        }
    }
    if let Some(s) = val.as_str() {
        let code = s.trim().to_ascii_uppercase();
        if !code.is_empty() {
            let disp = iata_city(&code)
                .map(|m| format!("{code} ({m})"))
                .unwrap_or_else(|| code.clone());
            return (code, disp);
        }
    }
    ("—".into(), "Auto".into())
}

pub fn parse_cf_ray_colo(header: &str) -> Option<(String, String)> {
    let suffix = header.trim().rsplit('-').next()?.trim();
    if suffix.len() == 3 && suffix.chars().all(|c| c.is_ascii_alphabetic()) {
        let code = suffix.to_ascii_uppercase();
        Some(parse_colo_info(Some(&serde_json::Value::String(code))))
    } else {
        None
    }
}

pub fn extract_ping_host(host_or_url: &str) -> Option<String> {
    let s = host_or_url.trim();
    let s = s
        .strip_prefix("https://")
        .or_else(|| s.strip_prefix("http://"))
        .unwrap_or(s);
    let authority = s.split('/').next().unwrap_or(s);
    let host = if authority.starts_with('[') {
        authority.split(']').next()?.trim_start_matches('[')
    } else {
        authority.split(':').next()?
    };
    let host = host.trim();
    (!host.is_empty()
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == ':'))
    .then(|| host.to_string())
}

pub fn parse_icmp_packet_loss(output: &str) -> Option<f64> {
    for line in output.lines() {
        let low = line.to_lowercase();
        if let Some(idx) = low.find("% packet loss") {
            let token = low[..idx]
                .split(|c: char| c.is_whitespace() || c == ',')
                .next_back()?
                .trim();
            if let Ok(val) = token.parse::<f64>() {
                if val.is_finite() && (0.0..=100.0).contains(&val) {
                    return Some(val);
                }
            }
        }
        if let Some(idx) = low.find("% loss)") {
            let token = low[..idx]
                .split(|c: char| c.is_whitespace() || c == '(')
                .next_back()?
                .trim();
            if let Ok(val) = token.parse::<f64>() {
                if val.is_finite() && (0.0..=100.0).contains(&val) {
                    return Some(val);
                }
            }
        }
    }
    None
}

fn measure_icmp_loss(host: &str, count: u32) -> Option<f64> {
    let count_str = count.to_string();
    let out = if cfg!(target_os = "windows") {
        silent_command("ping")
            .args(["-n", &count_str, "-w", "1000", host])
            .output()
            .ok()?
    } else {
        let wait_val = if cfg!(target_os = "macos") || cfg!(target_os = "freebsd") {
            "1000"
        } else {
            "1"
        };
        silent_command("ping")
            .args(["-n", "-c", &count_str, "-i", "0.2", "-W", wait_val, host])
            .output()
            .ok()?
    };
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    parse_icmp_packet_loss(&stdout).or_else(|| parse_icmp_packet_loss(&stderr))
}

const VPN_PREFIXES: [&str; 11] = [
    "utun", "tun", "tap", "wg", "tailscale", "ppp", "ipsec", "zt", "nordlynx", "proton", "mullvad",
];

fn is_vpn_iface(name: &str) -> bool {
    let low = name.to_lowercase();
    VPN_PREFIXES.iter().any(|p| low.starts_with(p))
}

fn is_windows_vpn_name(name: &str) -> bool {
    let low = name.to_lowercase();
    [
        "wireguard", "wintun", "tap", "tun", "tailscale", "vpn", "proton", "nord", "mullvad",
        "zerotier", "warp", "cloudflare", "openvpn",
    ]
    .iter()
    .any(|k| low.contains(k))
}

pub fn parse_windows_netsh_interfaces(output: &str) -> (String, Option<String>) {
    let mut wifi = String::new();
    let mut eth = String::new();
    let mut other = String::new();
    let mut vpn: Option<String> = None;

    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("Admin State") || trimmed.starts_with("---") {
            continue;
        }
        let cols: Vec<&str> = trimmed.split_whitespace().collect();
        if cols.len() < 4 || !cols[1].eq_ignore_ascii_case("connected") {
            continue;
        }
        let name = cols[3..].join(" ");
        if is_windows_vpn_name(&name) {
            if vpn.is_none() {
                vpn = Some(name);
            }
            continue;
        }
        let low = name.to_lowercase();
        if (low.contains("wi-fi") || low.contains("wifi") || low.contains("wireless")) && wifi.is_empty() {
            wifi = name;
        } else if (low.contains("ethernet") || low.contains("lan")) && eth.is_empty() {
            eth = name;
        } else if other.is_empty() {
            other = name;
        }
    }

    let phys = if !eth.is_empty() {
        eth
    } else if !wifi.is_empty() {
        wifi
    } else {
        other
    };
    (phys, vpn)
}

pub fn detect_local_interface() -> (String, String, String, String) {
    let mut lan_ip = "Unavailable".to_string();
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("1.1.1.1:80").is_ok() {
            if let Ok(addr) = sock.local_addr() {
                lan_ip = addr.ip().to_string();
            }
        }
    }

    let mut default_iface = String::new();
    let mut physical_fallback = String::new();
    let mut active_tunnels = Vec::new();

    if cfg!(target_os = "linux") {
        if let Ok(content) = std::fs::read_to_string("/proc/net/route") {
            for line in content.lines().skip(1) {
                let parts: Vec<&str> = line.split_whitespace().collect();
                if parts.len() >= 4 && parts[1] == "00000000" {
                    if let Ok(flags) = u32::from_str_radix(parts[3], 16) {
                        if flags & 2 != 0 {
                            let cand = parts[0];
                            if default_iface.is_empty() {
                                default_iface = cand.to_string();
                            }
                            if !is_vpn_iface(cand) && physical_fallback.is_empty() {
                                physical_fallback = cand.to_string();
                            }
                        }
                    }
                }
            }
        }
        if let Ok(entries) = std::fs::read_dir("/sys/class/net") {
            let mut names: Vec<String> = entries
                .flatten()
                .filter_map(|e| e.file_name().into_string().ok())
                .collect();
            names.sort();
            for net_if in names {
                if net_if == "lo" {
                    continue;
                }
                let state = std::fs::read_to_string(format!("/sys/class/net/{net_if}/operstate"))
                    .map(|s| s.trim().to_string())
                    .unwrap_or_default();
                if is_vpn_iface(&net_if) && (state == "up" || state == "unknown") {
                    active_tunnels.push(net_if);
                } else if physical_fallback.is_empty() && state == "up" {
                    physical_fallback = net_if;
                }
            }
        }
    } else if cfg!(target_os = "macos") {
        if let Ok(out) = silent_command("route").args(["-n", "get", "1.1.1.1"]).output() {
            let text = String::from_utf8_lossy(&out.stdout);
            for line in text.lines() {
                if let Some(rest) = line.trim().strip_prefix("interface:") {
                    default_iface = rest.trim().to_string();
                    break;
                }
            }
        }
        if let Ok(out) = silent_command("ifconfig").output() {
            let text = String::from_utf8_lossy(&out.stdout);
            let mut cur_if = String::new();
            for line in text.lines() {
                if !line.is_empty() && !line.starts_with(char::is_whitespace) {
                    if let Some((name, _)) = line.split_once(':') {
                        cur_if = name.to_string();
                    }
                } else if !cur_if.is_empty() && line.contains("inet ") && !line.contains("127.0.0.1") {
                    if is_vpn_iface(&cur_if) {
                        if !active_tunnels.contains(&cur_if) {
                            active_tunnels.push(cur_if.clone());
                        }
                    } else if physical_fallback.is_empty() && cur_if.starts_with("en") {
                        physical_fallback = cur_if.clone();
                    }
                }
            }
        }
    } else if cfg!(target_os = "windows") {
        if let Ok(out) = silent_command("netsh")
            .args(["interface", "show", "interface"])
            .output()
        {
            let text = String::from_utf8_lossy(&out.stdout);
            let (win_iface, win_vpn) = parse_windows_netsh_interfaces(&text);
            if !win_iface.is_empty() {
                physical_fallback = win_iface.clone();
                default_iface = win_iface;
            }
            if let Some(vpn) = win_vpn {
                active_tunnels.push(vpn);
            }
        }
    }

    let mut vpn_name = String::new();
    let mut phys_iface = default_iface.clone();
    if is_vpn_iface(&default_iface) {
        vpn_name = default_iface;
        phys_iface = physical_fallback;
    } else if !active_tunnels.is_empty() {
        vpn_name = active_tunnels[0].clone();
    }

    let (summary, iface_type) = if phys_iface.is_empty() {
        if vpn_name.is_empty() {
            ("Default route".into(), "Network".into())
        } else {
            ("Tunnel route".into(), "Tunnel".into())
        }
    } else {
        let low = phys_iface.to_lowercase();
        if cfg!(target_os = "linux")
            && (Path::new(&format!("/sys/class/net/{phys_iface}/wireless")).exists()
                || low.starts_with("wl"))
        {
            (format!("Wi-Fi ({phys_iface})"), "Wi-Fi".into())
        } else if low.contains("wi-fi") || low.contains("wifi") || low.contains("wireless") {
            (format!("Wi-Fi ({phys_iface})"), "Wi-Fi".into())
        } else if low.starts_with("en")
            || low.starts_with("eth")
            || low.contains("ethernet")
            || low.contains("lan")
        {
            let label = if cfg!(target_os = "macos") && phys_iface == "en0" {
                "Wi-Fi"
            } else {
                "Ethernet"
            };
            (format!("{label} ({phys_iface})"), label.into())
        } else {
            (phys_iface, "Network".into())
        }
    };

    (summary, iface_type, vpn_name, lan_ip)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latency_stats_and_bufferbloat_grades() {
        let (med, min, max, jit, loss) = compute_latency_stats(&[10.0, 12.0, 14.0], 1).unwrap();
        assert_eq!(med, 12.0);
        assert_eq!(min, 10.0);
        assert_eq!(max, 14.0);
        assert!((jit - 2.0).abs() < 1e-6);
        assert!((loss - 25.0).abs() < 1e-6);
        assert!(compute_latency_stats(&[], 3).is_none());

        assert_eq!(bufferbloat_grade(12.0, Some(15.0)), "A+");
        assert_eq!(bufferbloat_grade(12.0, Some(22.0)), "A");
        assert_eq!(bufferbloat_grade(12.0, Some(38.0)), "B");
        assert_eq!(bufferbloat_grade(12.0, Some(65.0)), "C");
        assert_eq!(bufferbloat_grade(12.0, Some(120.0)), "D");
        assert_eq!(bufferbloat_grade(12.0, Some(200.0)), "F");
        assert_eq!(bufferbloat_grade(12.0, None), "—");
    }

    #[test]
    fn steady_state_mbps_and_stream_scaling() {
        assert_eq!(adaptive_target_streams(10.0), 2);
        assert_eq!(adaptive_target_streams(50.0), 4);
        assert_eq!(adaptive_target_streams(200.0), 6);
        assert_eq!(adaptive_target_streams(900.0), 8);

        let mut slices = vec![(0.2, 40.0), (0.5, 90.0)];
        for i in 0..12 {
            slices.push((1.3 + i as f64 * 0.1, 500.0));
        }
        let steady = compute_steady_state_mbps(&slices, 100_000_000, 2.5);
        assert!((steady - 500.0).abs() < 1.0);
    }

    #[test]
    fn parses_icmp_loss_across_platforms() {
        assert_eq!(
            parse_icmp_packet_loss("10 packets transmitted, 9 received, 10% packet loss, time 1805ms"),
            Some(10.0)
        );
        assert_eq!(
            parse_icmp_packet_loss("10 packets transmitted, 10 packets received, 0.0% packet loss"),
            Some(0.0)
        );
        assert_eq!(
            parse_icmp_packet_loss("    Packets: Sent = 10, Received = 8, Lost = 2 (20% loss),"),
            Some(20.0)
        );
        assert_eq!(parse_icmp_packet_loss("no summary line"), None);
    }

    #[test]
    fn parses_cf_ray_netsh_and_privacy_redaction() {
        let (code, disp) = parse_cf_ray_colo("8f1234567890abcd-SIN").unwrap();
        assert_eq!(code, "SIN");
        assert!(disp.contains("Singapore"));

        let netsh = "\
Admin State    State          Type             Interface Name
-------------------------------------------------------------------------
Enabled        Connected      Dedicated        Wi-Fi
Enabled        Connected      Dedicated        WireGuard Tunnel
Enabled        Disconnected   Dedicated        Ethernet";
        let (phys, vpn) = parse_windows_netsh_interfaces(netsh);
        assert_eq!(phys, "Wi-Fi");
        assert_eq!(vpn.as_deref(), Some("WireGuard Tunnel"));

        let meta = NetworkMeta {
            isp: "Example Telecom".into(),
            asn: "AS12345".into(),
            public_ip: "203.0.113.5".into(),
            lan_ip: "192.168.1.42".into(),
            vpn_name: "wg0".into(),
            ..NetworkMeta::default()
        };
        let red = meta.redacted();
        assert!(!red.public_ip.contains("203.0.113"));
        assert!(!red.lan_ip.contains("192.168"));
        assert_eq!(red.isp, "Redacted");
        assert_eq!(red.vpn_name, "Redacted");
    }
}

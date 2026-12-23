//! Standalone CLI for Pulse internet speed tests, server listing, history, and diagnostics.

use std::io::Write;
use std::process::ExitCode;

use clap::{Parser, ValueEnum};
use pulse_core::doctor::run_diagnostics;
use pulse_core::health::build_verdict;
use pulse_core::history::{AppHistory, RunRecord};
use pulse_core::internet::{
    bufferbloat_grade, check_expected_edge, fetch_network_meta, run_internet_test, InternetEvent,
    InternetOptions, InternetResult, SIZE_PRESETS,
};
use pulse_core::servers::{
    default_servers_cache_path, filter_servers, load_server_catalog, resolve_server,
};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

#[derive(ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
enum OutputFormat {
    Pretty,
    Simple,
    Json,
    Csv,
}

#[derive(ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
enum PresetArg {
    Quick,
    Standard,
    Extended,
}

#[derive(Parser, Debug)]
#[command(name = "pulse-cli", version, about = "Pulse internet speed test and diagnostics CLI")]
struct Cli {
    #[arg(long, value_enum, default_value_t = OutputFormat::Pretty)]
    format: OutputFormat,

    #[arg(long, conflicts_with_all = ["json", "csv"], help = "Print compact plain output")]
    simple: bool,

    #[arg(long, conflicts_with_all = ["simple", "csv"], help = "Print JSON output")]
    json: bool,

    #[arg(long, conflicts_with_all = ["simple", "json"], help = "Print CSV output")]
    csv: bool,

    #[arg(long, value_enum, default_value_t = PresetArg::Standard)]
    preset: PresetArg,

    #[arg(long, value_parser = clap::value_parser!(u64).range(2..=60), help = "Seconds per transfer phase (2-60)")]
    duration: Option<u64>,

    #[arg(long, value_parser = clap::value_parser!(u16).range(1..=16), help = "Fixed parallel streams (default: adaptive)")]
    streams: Option<u16>,

    #[arg(long, value_parser = clap::value_parser!(u64).range(10..=10000), help = "Safety transfer cap per phase in MB")]
    max_bytes: Option<u64>,

    #[arg(long, help = "Server ID, name, or HTTPS URL")]
    server: Option<String>,

    #[arg(long, help = "Filter or select server by country code or name")]
    country: Option<String>,

    #[arg(long, help = "List available speed test servers")]
    list_servers: bool,

    #[arg(long, help = "Warn and flag edge_matched=false if edge IATA differs")]
    expect_edge: Option<String>,

    #[arg(long, help = "Redact ISP, IP, location, interface, and VPN in output")]
    privacy: bool,

    #[arg(long, help = "Do not save result to local history")]
    no_save: bool,

    #[arg(long, help = "Run runtime, TLS, DNS, endpoint, and history checks")]
    doctor: bool,

    #[arg(long, help = "Skip network checks in --doctor")]
    offline: bool,

    #[arg(long, num_args = 0..=1, default_missing_value = "20", value_name = "N", help = "Print saved run history")]
    history: Option<usize>,
}

fn resolve_format(cli: &Cli) -> OutputFormat {
    if cli.json {
        OutputFormat::Json
    } else if cli.simple {
        OutputFormat::Simple
    } else if cli.csv {
        OutputFormat::Csv
    } else {
        cli.format
    }
}

fn format_simple(res: &InternetResult) -> String {
    format!(
        "Ping: {:.1} ms\nDownload: {:.2} Mbps\nUpload: {:.2} Mbps\nJitter: {:.1} ms\nLoss: {:.1}% ({})",
        res.ping_ms, res.down_mbps, res.up_mbps, res.jitter_ms, res.packet_loss_pct, res.loss_source
    )
}

fn csv_escape(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') || s.contains('\r') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

fn format_csv(res: &InternetResult, privacy: bool) -> String {
    let meta = if privacy {
        res.meta.redacted()
    } else {
        res.meta.clone()
    };
    let grade = bufferbloat_grade(res.ping_ms, res.down_loaded_ms.or(res.up_loaded_ms));
    let dl_ms = res.down_loaded_ms.map(|v| format!("{v:.1}")).unwrap_or_default();
    let ul_ms = res.up_loaded_ms.map(|v| format!("{v:.1}")).unwrap_or_default();
    format!(
        "server,ping_ms,jitter_ms,loss_pct,loss_source,download_mbps,upload_mbps,down_loaded_ms,up_loaded_ms,bufferbloat,isp,edge,iface,vpn\n{},{:.1},{:.1},{:.1},{},{:.2},{:.2},{},{},{},{},{},{},{}",
        csv_escape(&res.server_id),
        res.ping_ms,
        res.jitter_ms,
        res.packet_loss_pct,
        csv_escape(&res.loss_source),
        res.down_mbps,
        res.up_mbps,
        dl_ms,
        ul_ms,
        grade,
        csv_escape(&meta.isp_display()),
        csv_escape(&meta.colo_display),
        csv_escape(&meta.iface_summary),
        csv_escape(&meta.vpn_name),
    )
}

fn print_history(limit: usize, fmt: OutputFormat, privacy: bool) {
    let h = AppHistory::load();
    let rows: Vec<&RunRecord> = if limit == 0 {
        h.runs.iter().collect()
    } else {
        h.runs.iter().take(limit).collect()
    };
    if fmt == OutputFormat::Json {
        let out: Vec<_> = rows
            .iter()
            .map(|r| {
                let host = if privacy { "redacted" } else { r.host.as_str() };
                serde_json::json!({
                    "timestamp_unix": r.timestamp_unix,
                    "host": host,
                    "port": r.port,
                    "protocol": r.protocol,
                    "download_or_avg_mbps": r.avg_mbps,
                    "upload_mbps": r.upload_mbps,
                    "peak_mbps": r.peak_mbps,
                    "ping_ms": r.ping_ms,
                    "health": r.health_label,
                })
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&out).unwrap());
        return;
    }
    if rows.is_empty() {
        println!("No saved runs.");
        return;
    }
    println!("{:<26} {:<8} {:>12} {:>12} {:<10}", "Endpoint", "Type", "Down/Avg", "Up/Peak", "Verdict");
    for r in rows {
        let host = if privacy { "redacted".into() } else { format!("{}:{}", r.host, r.port) };
        let up_or_peak = r.upload_mbps.unwrap_or(r.peak_mbps);
        println!(
            "{:<26} {:<8} {:>8.1} Mbps {:>8.1} Mbps {:<10}",
            host, r.protocol, r.avg_mbps, up_or_peak, r.health_label
        );
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    let fmt = resolve_format(&cli);

    if cli.doctor {
        let rep = run_diagnostics(cli.offline);
        if fmt == OutputFormat::Json {
            println!("{}", serde_json::to_string_pretty(&rep).unwrap());
        } else {
            println!("{}", rep.to_text());
        }
        return if rep.ok {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }

    if let Some(limit) = cli.history {
        print_history(limit, fmt, cli.privacy);
        return ExitCode::SUCCESS;
    }

    let catalog = load_server_catalog(&default_servers_cache_path(), !cli.offline);

    if cli.list_servers {
        let filtered = filter_servers(&catalog, cli.country.as_deref().unwrap_or(""));
        if fmt == OutputFormat::Json {
            println!("{}", serde_json::to_string_pretty(&filtered).unwrap());
        } else {
            println!("{:<18} {:<8} {:<30} {}", "ID", "Country", "Name", "Host");
            for s in filtered {
                println!("{:<18} {:<8} {:<30} {}", s.id, s.country, s.name, s.host);
            }
        }
        return ExitCode::SUCCESS;
    }

    let server = match resolve_server(cli.server.as_deref(), cli.country.as_deref(), &catalog) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    };

    let preset_idx = match cli.preset {
        PresetArg::Quick => 0,
        PresetArg::Standard => 1,
        PresetArg::Extended => 2,
    };
    let preset = SIZE_PRESETS[preset_idx];
    let opts = InternetOptions {
        duration_secs: cli.duration.unwrap_or(preset.duration_secs),
        streams: cli.streams.map(usize::from),
        max_down_bytes: cli.max_bytes.map(|mb| mb * 1_000_000).unwrap_or(preset.down_bytes),
        max_up_bytes: cli.max_bytes.map(|mb| mb * 1_000_000).unwrap_or(preset.up_bytes),
    };

    if fmt == OutputFormat::Pretty {
        let meta = fetch_network_meta();
        let shown = if cli.privacy { meta.redacted() } else { meta };
        println!("Pulse v{}", env!("CARGO_PKG_VERSION"));
        println!("Server    : {} ({})", server.name, server.host);
        println!("ISP       : {}", shown.isp_display());
        println!("Interface : {} (LAN {})", shown.iface_summary, shown.lan_ip);
        if !shown.vpn_name.is_empty() {
            println!("VPN       : {}", shown.vpn_name);
        }
        println!("Edge      : {}", shown.colo_display);
    }

    let cancel = CancellationToken::new();
    let cancel_sig = cancel.clone();
    tokio::spawn(async move {
        let _ = tokio::signal::ctrl_c().await;
        cancel_sig.cancel();
    });

    let (tx, mut rx) = mpsc::channel::<InternetEvent>(128);
    let task = tokio::spawn(run_internet_test(server.clone(), opts, tx, cancel.clone()));

    let mut final_result: Option<InternetResult> = None;
    let mut err_msg: Option<String> = None;
    while let Some(ev) = rx.recv().await {
        match ev {
            InternetEvent::Phase(_, _, msg) if fmt == OutputFormat::Pretty => {
                print!("\r\x1b[2K{msg}");
                let _ = std::io::stdout().flush();
            }
            InternetEvent::Complete(res) => final_result = Some(res),
            InternetEvent::Error(e) => err_msg = Some(e),
            _ => {}
        }
    }
    let _ = task.await;

    if fmt == OutputFormat::Pretty {
        println!("\r\x1b[2K");
    }

    if cancel.is_cancelled() {
        eprintln!("Cancelled.");
        return ExitCode::from(130);
    }
    if let Some(e) = err_msg {
        if fmt == OutputFormat::Json {
            println!("{}", serde_json::to_string_pretty(&serde_json::json!({ "ok": false, "error": e })).unwrap());
        } else {
            eprintln!("error: {e}");
        }
        return ExitCode::FAILURE;
    }

    let Some(res) = final_result else {
        eprintln!("error: no result produced");
        return ExitCode::FAILURE;
    };

    if !cli.no_save {
        let mut history = AppHistory::load();
        let verdict = build_verdict(None, Some(res.jitter_ms), Some(res.packet_loss_pct));
        let peak = res.down_samples.iter().copied().fold(res.down_mbps, f64::max);
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        history.record_run(RunRecord {
            timestamp_unix: ts,
            host: res.server_name.clone(),
            port: 443,
            protocol: "Internet".into(),
            avg_mbps: res.down_mbps,
            peak_mbps: peak,
            health_label: verdict.overall.label().to_string(),
            upload_mbps: Some(res.up_mbps),
            ping_ms: Some(res.ping_ms),
            down_loaded_ms: res.down_loaded_ms,
            up_loaded_ms: res.up_loaded_ms,
        });
    }

    let (expected_edge, edge_matched) =
        check_expected_edge(cli.expect_edge.as_deref(), &res.meta.colo_code);
    if edge_matched == Some(false) {
        let exp = expected_edge.as_deref().unwrap_or("");
        let got = if cli.privacy { "redacted" } else { res.meta.colo_code.as_str() };
        eprintln!("warning: expected edge {exp}, got {got}");
    }

    let grade = bufferbloat_grade(res.ping_ms, res.down_loaded_ms.or(res.up_loaded_ms));
    let round1 = |v: f64| (v * 10.0).round() / 10.0;
    let round2 = |v: f64| (v * 100.0).round() / 100.0;

    match fmt {
        OutputFormat::Simple => println!("{}", format_simple(&res)),
        OutputFormat::Csv => println!("{}", format_csv(&res, cli.privacy)),
        OutputFormat::Json => {
            let meta = if cli.privacy {
                res.meta.redacted()
            } else {
                res.meta.clone()
            };
            let payload = serde_json::json!({
                "ok": true,
                "version": env!("CARGO_PKG_VERSION"),
                "server_id": res.server_id,
                "server_name": res.server_name,
                "privacy_mode": cli.privacy,
                "ping_ms": round1(res.ping_ms),
                "ping_min_ms": round1(res.ping_min_ms),
                "ping_max_ms": round1(res.ping_max_ms),
                "jitter_ms": round1(res.jitter_ms),
                "packet_loss_pct": round1(res.packet_loss_pct),
                "loss_source": res.loss_source,
                "download_mbps": round2(res.down_mbps),
                "upload_mbps": round2(res.up_mbps),
                "down_loaded_ms": res.down_loaded_ms.map(round1),
                "up_loaded_ms": res.up_loaded_ms.map(round1),
                "bufferbloat_grade": grade,
                "down_streams": res.down_streams,
                "up_streams": res.up_streams,
                "down_mb": round1(res.down_mb),
                "up_mb": round1(res.up_mb),
                "expected_edge": expected_edge,
                "edge_matched": edge_matched,
                "profile": meta,
            });
            println!("{}", serde_json::to_string_pretty(&payload).unwrap());
        }
        OutputFormat::Pretty => {
            println!("Ping       : {:.1} ms (min {:.1}, max {:.1})", res.ping_ms, res.ping_min_ms, res.ping_max_ms);
            println!("Jitter     : {:.1} ms", res.jitter_ms);
            println!("Loss       : {:.1}% ({})", res.packet_loss_pct, res.loss_source);
            println!("Download   : {:.2} Mbps ({} streams, {:.1} MB)", res.down_mbps, res.down_streams, res.down_mb);
            println!("Upload     : {:.2} Mbps ({} streams, {:.1} MB)", res.up_mbps, res.up_streams, res.up_mb);
            if let Some(dl) = res.down_loaded_ms {
                println!("Loaded DL  : {dl:.1} ms");
            }
            if let Some(ul) = res.up_loaded_ms {
                println!("Loaded UL  : {ul:.1} ms");
            }
            println!("Bufferbloat: {grade}");
        }
    }

    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_core::internet::NetworkMeta;

    fn sample_result() -> InternetResult {
        InternetResult {
            server_id: "cloudflare".into(),
            server_name: "Cloudflare Anycast".into(),
            ping_ms: 12.4,
            ping_min_ms: 10.8,
            ping_max_ms: 16.2,
            jitter_ms: 1.4,
            packet_loss_pct: 0.0,
            loss_source: "ICMP".into(),
            down_mbps: 482.6,
            up_mbps: 214.3,
            down_loaded_ms: Some(18.2),
            up_loaded_ms: Some(24.5),
            down_streams: 6,
            up_streams: 4,
            down_mb: 480.0,
            up_mb: 210.0,
            down_samples: vec![450.0, 482.6],
            up_samples: vec![200.0, 214.3],
            meta: NetworkMeta {
                isp: "Example Fiber".into(),
                public_ip: "203.0.113.10".into(),
                colo_code: "SIN".into(),
                colo_display: "SIN (Singapore, SG)".into(),
                iface_summary: "Ethernet (en0)".into(),
                ..NetworkMeta::default()
            },
        }
    }

    #[test]
    fn cli_parses_flags_and_formats() {
        let cli = Cli::try_parse_from(["pulse-cli", "--json", "--privacy", "--preset", "quick", "--expect-edge", "SIN"]).unwrap();
        assert_eq!(resolve_format(&cli), OutputFormat::Json);
        assert!(cli.privacy);
        assert_eq!(cli.preset, PresetArg::Quick);

        let res = sample_result();
        let simple = format_simple(&res);
        assert!(simple.contains("482.60 Mbps"));
        assert!(simple.contains("ICMP"));

        let csv = format_csv(&res, true);
        assert!(csv.starts_with("server,ping_ms,"));
        assert!(csv.contains("Redacted"));
        assert!(!csv.contains("Example Fiber"));
    }
}

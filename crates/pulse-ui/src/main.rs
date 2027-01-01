#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![forbid(unsafe_code)]

mod state;
mod theme;
mod views;

use pulse_core::config::Preset;
use pulse_core::doctor::{DoctorCheck, DoctorReport, DoctorStatus};
use pulse_core::health::build_verdict;
use pulse_core::history::RunRecord;
use pulse_core::internet::{InternetPhase, NetworkMeta};
use pulse_core::report::IntervalSample;
use rune::{App, AppSpec, ColorScheme, Key, KeyEvent, Tx};
use state::{set_edit, AppMode, AppState, NavTab, RunStatus};

fn sample_meta() -> NetworkMeta {
    NetworkMeta {
        isp: "Dhiraagu Fiber".into(),
        asn: "AS7642".into(),
        location: "Malé, MV".into(),
        public_ip: "203.0.113.42".into(),
        colo_code: "SIN".into(),
        colo_display: "SIN (Singapore, SG)".into(),
        edge_server: "speed.cloudflare.com (Anycast)".into(),
        iface_summary: "Ethernet (en0)".into(),
        iface_type: "Ethernet".into(),
        vpn_name: String::new(),
        lan_ip: "192.168.1.24".into(),
    }
}

fn seed_complete_internet(s: &mut AppState) {
    let dl = [
        180.0_f32, 310.0, 420.0, 468.0, 479.0, 486.0, 491.0, 484.0, 480.0, 482.6,
    ];
    let ul = [
        85.0_f32, 142.0, 178.0, 198.0, 206.0, 211.0, 216.0, 213.0, 212.0, 214.3,
    ];
    s.mode = AppMode::Internet;
    s.status = RunStatus::Complete;
    s.internet_phase = InternetPhase::Done;
    s.internet_progress = 1.0;
    s.net_meta = sample_meta();
    s.down_mbps = 482.6;
    s.up_mbps = 214.3;
    s.live_mbps = 482.6;
    s.avg_mbps = 482.6;
    s.peak_mbps = 491.0;
    s.ping_ms = Some(12.4);
    s.ping_min_ms = Some(10.8);
    s.ping_max_ms = Some(16.2);
    s.jitter_ms = Some(1.4);
    s.loss_percent = Some(0.0);
    s.loss_source = Some("ICMP".into());
    s.down_loaded_ms = Some(18.2);
    s.up_loaded_ms = Some(24.5);
    s.down_samples = dl.to_vec();
    s.up_samples = ul.to_vec();
    s.sample_labels = (1..=dl.len()).map(|i| format!("{i}.0s")).collect();
    s.verdict = build_verdict(None, Some(1.4), Some(0.0));
    s.status_message = s.verdict.summary_line.clone();
    s.history.runs = vec![
        RunRecord {
            timestamp_unix: 1_760_010_000,
            host: "Cloudflare Anycast".into(),
            port: 443,
            protocol: "Internet".into(),
            avg_mbps: 482.6,
            peak_mbps: 491.0,
            health_label: "HEALTHY".into(),
            upload_mbps: Some(214.3),
            ping_ms: Some(12.4),
            down_loaded_ms: Some(18.2),
            up_loaded_ms: Some(24.5),
        },
        RunRecord {
            timestamp_unix: 1_760_000_000,
            host: "192.168.1.50".into(),
            port: 5201,
            protocol: "TCP".into(),
            avg_mbps: 936.4,
            peak_mbps: 951.0,
            health_label: "HEALTHY".into(),
            upload_mbps: None,
            ping_ms: None,
            down_loaded_ms: None,
            up_loaded_ms: None,
        },
    ];
    s.logs = vec![
        "Selected server: Cloudflare Anycast (speed.cloudflare.com)".into(),
        "Latency: 12.4 ms (min 10.8, max 16.2), jitter 1.4 ms, loss 0.0% (ICMP)".into(),
        "Download: 482.60 Mbps (480.0 MB, 6 streams)".into(),
        "Upload: 214.30 Mbps (210.0 MB, 4 streams)".into(),
    ];
    s.doctor_report = Some(DoctorReport {
        ok: true,
        checks: vec![
            DoctorCheck {
                name: "Runtime".into(),
                status: DoctorStatus::Ok,
                detail: "Pulse 0.2.0 · windows x86_64".into(),
            },
            DoctorCheck {
                name: "TLS".into(),
                status: DoctorStatus::Ok,
                detail: "rustls + webpki-roots bundled".into(),
            },
            DoctorCheck {
                name: "Interface".into(),
                status: DoctorStatus::Ok,
                detail: "Ethernet (en0) · LAN 192.168.1.24".into(),
            },
            DoctorCheck {
                name: "DNS".into(),
                status: DoctorStatus::Ok,
                detail: "speed.cloudflare.com -> 104.16.132.229 (14 ms)".into(),
            },
            DoctorCheck {
                name: "Endpoint".into(),
                status: DoctorStatus::Ok,
                detail: "speed.cloudflare.com HTTP 200 (28 ms)".into(),
            },
            DoctorCheck {
                name: "History".into(),
                status: DoctorStatus::Ok,
                detail: "AppData/Local/Pulse/history.json (2 runs)".into(),
            },
            DoctorCheck {
                name: "External iperf3".into(),
                status: DoctorStatus::Ok,
                detail: "Not installed (built-in Rust engine active)".into(),
            },
        ],
    });
}

fn seed_complete_tcp(s: &mut AppState) {
    let vals = [
        412.0_f32, 628.0, 810.0, 892.0, 938.0, 944.0, 951.0, 946.0, 939.0, 942.0,
    ];
    s.mode = AppMode::Client;
    set_edit(&mut s.host, "192.168.1.50");
    set_edit(&mut s.port, "5201");
    s.active_preset = Some(Preset::MaxSpeed);
    s.protocol_idx = 0;
    s.direction_idx = 1;
    s.status = RunStatus::Complete;
    s.samples_mbps = vals.to_vec();
    s.sample_labels = (1..=vals.len()).map(|i| format!("{i}.0s")).collect();
    s.report_samples = vals
        .iter()
        .enumerate()
        .map(|(i, &v)| IntervalSample {
            start_sec: i as f64,
            end_sec: (i + 1) as f64,
            mbps: v as f64,
            retransmits: Some(if i == 2 { 1 } else { 0 }),
            jitter_ms: None,
            loss_percent: None,
            omitted: i < 2,
        })
        .collect();
    s.live_mbps = 942.0;
    s.avg_mbps = 936.4;
    s.peak_mbps = 951.0;
    s.retransmits = Some(1);
    s.jitter_ms = None;
    s.loss_percent = None;
    s.verdict = build_verdict(Some(1), None, None);
    s.status_message = s.verdict.summary_line.clone();
    s.history.runs = vec![
        RunRecord {
            timestamp_unix: 1_760_000_000,
            host: "192.168.1.50".into(),
            port: 5201,
            protocol: "TCP".into(),
            avg_mbps: 936.4,
            peak_mbps: 951.0,
            health_label: "HEALTHY".into(),
            upload_mbps: None,
            ping_ms: None,
            down_loaded_ms: None,
            up_loaded_ms: None,
        },
        RunRecord {
            timestamp_unix: 1_759_999_000,
            host: "10.0.0.12".into(),
            port: 5201,
            protocol: "UDP".into(),
            avg_mbps: 9.8,
            peak_mbps: 10.1,
            health_label: "DEGRADED".into(),
            upload_mbps: None,
            ping_ms: None,
            down_loaded_ms: None,
            up_loaded_ms: None,
        },
    ];
    s.history.recent_hosts = vec![
        "192.168.1.50".into(),
        "10.0.0.12".into(),
        "127.0.0.1".into(),
    ];
    s.logs = vec![
        "Connected to 192.168.1.50:5201".into(),
        "TCP 4 streams reverse download (omit 2s)".into(),
        "Interval 0.0-1.0s: 412.0 Mbps (omitted)".into(),
        "Interval 1.0-2.0s: 628.0 Mbps (omitted)".into(),
        "Interval 2.0-3.0s: 810.0 Mbps, 1 retransmit".into(),
        "Summary: 936.4 Mbps avg, 951.0 Mbps peak, 1 retransmit".into(),
    ];
    s.last_report = Some(pulse_core::report::SessionReport::from_session(
        &s.build_config(),
        s.avg_mbps,
        s.peak_mbps,
        s.retransmits,
        s.jitter_ms,
        s.loss_percent,
        &s.verdict,
        s.report_samples.clone(),
    ));
}

fn on_key(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    match ev.key {
        Key::Escape => {
            if s.select_open.is_some() {
                s.select_open = None;
                return true;
            }
            if s.status.is_active() {
                s.start_or_stop(tx);
                return true;
            }
            false
        }
        Key::Command('1') => {
            s.tab = NavTab::Monitor;
            true
        }
        Key::Command('2') => {
            s.tab = NavTab::Parameters;
            true
        }
        Key::Command('3') => {
            s.tab = NavTab::History;
            true
        }
        Key::Command('4') => {
            s.tab = NavTab::Diagnostics;
            if s.doctor_report.is_none() && !s.doctor_running {
                s.run_doctor();
            }
            true
        }
        Key::Command('5') => {
            s.tab = NavTab::Console;
            true
        }
        Key::Command('p') | Key::Command('P') => {
            s.toggle_privacy();
            true
        }
        _ => false,
    }
}

fn main() {
    let headless = rune::is_headless();
    let spec = AppSpec::<AppState> {
        min_size: Some((980.0, 640.0)),
        on_key: Some(on_key),
        scenes: &[
            ("idle", |_: &mut AppState| {}),
            ("internet", seed_complete_internet),
            ("internet-graph", |s: &mut AppState| {
                seed_complete_internet(s);
                s.graph_mode = true;
            }),
            ("internet-privacy", |s: &mut AppState| {
                seed_complete_internet(s);
                s.privacy_mode = true;
            }),
            ("diagnostics", |s: &mut AppState| {
                seed_complete_internet(s);
                s.tab = NavTab::Diagnostics;
            }),
            ("complete", seed_complete_tcp),
            ("graph", |s: &mut AppState| {
                seed_complete_tcp(s);
                s.graph_mode = true;
            }),
            ("udp", |s: &mut AppState| {
                seed_complete_tcp(s);
                s.apply_preset(Preset::VoipGaming);
                s.status = RunStatus::Complete;
                s.live_mbps = 9.9;
                s.avg_mbps = 9.8;
                s.peak_mbps = 10.2;
                s.retransmits = None;
                s.jitter_ms = Some(1.42);
                s.loss_percent = Some(0.04);
                s.verdict = build_verdict(None, Some(1.42), Some(0.04));
                s.status_message = s.verdict.summary_line.clone();
            }),
            ("parameters", |s: &mut AppState| {
                seed_complete_tcp(s);
                s.tab = NavTab::Parameters;
            }),
            ("history", |s: &mut AppState| {
                seed_complete_internet(s);
                s.tab = NavTab::History;
            }),
            ("error", |s: &mut AppState| {
                s.mode = AppMode::Client;
                s.status = RunStatus::Error;
                s.error_banner =
                    Some("Connection timed out reaching 192.168.1.50:5201".into());
                s.status_message = "Check target IP and server listener".into();
            }),
        ],
        ..AppSpec::new("Pulse", (1160.0, 760.0), || AppState::new(false), views::view)
    };

    let mut app = App::new(spec);
    let handle = app.handle();
    app = app.init(move || {
        let mut s = AppState::new(!headless);
        s.app_handle = Some(handle.clone());
        if !headless {
            s.spawn_startup_tasks();
        }
        s
    });
    if !headless {
        let initial_dark = pulse_core::history::AppHistory::load().dark_mode;
        app = app.color_scheme(if initial_dark {
            ColorScheme::Dark
        } else {
            ColorScheme::Light
        });
    }
    app.run();
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    #[test]
    fn switching_tabs_modes_and_privacy_updates_state() {
        let mut rt = Runtime::new(
            AppState::new(false),
            views::view,
            (1160.0, 760.0),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.frame(0.0);
        assert_eq!(rt.state.mode, AppMode::Internet);
        assert_eq!(rt.state.tab, NavTab::Monitor);

        let (dx, dy) = rt.find("nav-diagnostics").unwrap();
        rt.pointer_down(dx, dy);
        rt.pointer_up(dx, dy);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.tab, NavTab::Diagnostics);

        let (px, py) = rt.find("nav-parameters").unwrap();
        rt.pointer_down(px, py);
        rt.pointer_up(px, py);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.tab, NavTab::Parameters);

        rt.state.mode = AppMode::Client;
        let (mx, my) = rt.find("nav-monitor").unwrap();
        rt.pointer_down(mx, my);
        rt.pointer_up(mx, my);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.tab, NavTab::Monitor);

        let (vx, vy) = rt.find("preset-voip").unwrap();
        rt.pointer_down(vx, vy);
        rt.pointer_up(vx, vy);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.active_preset, Some(Preset::VoipGaming));
        assert_eq!(rt.state.protocol_idx, 1);

        assert!(!rt.state.privacy_mode);
        rt.state.toggle_privacy();
        assert!(rt.state.privacy_mode);
        assert!(rt.state.telemetry_summary_line().contains("redacted"));
        assert!(rt.find("footer-kofi").is_some());
        assert!(rt.find("footer-site").is_some());
    }

    #[test]
    fn empty_host_reports_validation_error() {
        let mut rt = Runtime::new(
            AppState::new(false),
            views::view,
            (1160.0, 760.0),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.state.mode = AppMode::Client;
        set_edit(&mut rt.state.host, "   ");
        rt.frame(0.0);
        let cfg = rt.state.build_config();
        assert!(cfg.validate().is_err());
    }
}

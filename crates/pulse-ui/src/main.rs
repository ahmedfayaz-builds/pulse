#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![forbid(unsafe_code)]

mod state;
mod theme;
mod views;

use pulse_core::config::Preset;
use pulse_core::health::build_verdict;
use pulse_core::history::RunRecord;
use pulse_core::report::IntervalSample;
use rune::{App, AppSpec, ColorScheme, Key, KeyEvent, Tx};
use state::{AppState, NavTab, RunStatus, set_edit};

fn seed_complete_tcp(s: &mut AppState) {
    let vals = [
        412.0_f32, 628.0, 810.0, 892.0, 938.0, 944.0, 951.0, 946.0, 939.0, 942.0,
    ];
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
        },
        RunRecord {
            timestamp_unix: 1_759_999_000,
            host: "10.0.0.12".into(),
            port: 5201,
            protocol: "UDP".into(),
            avg_mbps: 9.8,
            peak_mbps: 10.1,
            health_label: "DEGRADED".into(),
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
            s.tab = NavTab::Console;
            true
        }
        _ => false,
    }
}

fn main() {
    let headless = rune::is_headless();
    let spec = AppSpec::<AppState> {
        min_size: Some((960.0, 640.0)),
        on_key: Some(on_key),
        scenes: &[
            ("idle", |_: &mut AppState| {}),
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
                seed_complete_tcp(s);
                s.tab = NavTab::History;
            }),
            ("error", |s: &mut AppState| {
                s.status = RunStatus::Error;
                s.error_banner =
                    Some("Connection timed out reaching 192.168.1.50:5201".into());
                s.status_message = "Check target IP and server listener".into();
            }),
        ],
        ..AppSpec::new(
            "Pulse",
            (1160.0, 760.0),
            || AppState::new(false),
            views::view,
        )
    };

    let mut app = App::new(spec);
    let handle = app.handle();
    app = app.init(move || {
        let mut s = AppState::new(!headless);
        s.app_handle = Some(handle.clone());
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
    fn switching_tabs_and_stage_mode_updates_state() {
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
        assert_eq!(rt.state.tab, NavTab::Monitor);
        assert!(!rt.state.graph_mode);

        let (px, py) = rt.find("nav-parameters").unwrap();
        rt.pointer_down(px, py);
        rt.pointer_up(px, py);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.tab, NavTab::Parameters);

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
        set_edit(&mut rt.state.host, "   ");
        rt.frame(0.0);
        let cfg = rt.state.build_config();
        assert!(cfg.validate().is_err());
    }
}

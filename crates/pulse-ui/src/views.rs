//! Declarative Rune UI for Pulse following an instrument-grade, unslopped design system.

use std::f32::consts::PI;

use pulse_core::config::Preset;
use pulse_core::doctor::DoctorStatus;
use pulse_core::health::HealthStatus;
use pulse_core::internet::{InternetPhase, SIZE_PRESETS};
use rune::{
    canvas, col, el, hairline, icon, row, spacer, text, Color, Cx, El, Icon, LineCap, Path,
    ScrollSpec, Shape, TextStyle, Tx,
};
use rune_kit_core::{
    root, Button, ButtonSkin, ButtonVariant, Callout, ControlSize, Field, IconButton,
    IconButtonVariant, Kit, LineChart, SegmentedControl, Select, SelectAppearance, Switch,
    TextInput,
};

use crate::state::{
    readiness_labels, AppMode, AppState, NavTab, RunStatus, CONGESTION_ALGOS, DIRECTIONS,
    PROTOCOLS, STOP_MODES,
};
use crate::theme::{self, Colors};

fn tabular(style: TextStyle) -> TextStyle {
    style.features("'tnum' 1")
}

fn verdict_sentence_label(status: HealthStatus) -> &'static str {
    match status {
        HealthStatus::Healthy => "Healthy",
        HealthStatus::Warning => "Degraded",
        HealthStatus::Critical => "Critical",
        HealthStatus::Unknown => "Waiting",
    }
}

fn history_verdict_label(raw: &str) -> &'static str {
    match raw {
        "HEALTHY" => "Healthy",
        "DEGRADED" => "Degraded",
        "CRITICAL" => "Critical",
        _ => "Waiting",
    }
}

fn mono_style(k: &Kit, size: f32) -> TextStyle {
    TextStyle {
        size,
        line_height: size + 4.0,
        weight: 400.0,
        ..k.ty.mono
    }
    .features("'tnum' 1")
}

fn ui_style(k: &Kit, size: f32, weight: f32) -> TextStyle {
    TextStyle {
        size,
        line_height: size + 6.0,
        weight,
        ..k.ty.ui
    }
}

fn metric_num_style(k: &Kit, size: f32) -> TextStyle {
    TextStyle {
        size,
        line_height: size + 4.0,
        weight: 500.0,
        ..k.ty.ui
    }
    .features("'tnum' 1")
}

pub fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let dark = if rune::is_headless() {
        cx.system_dark()
    } else {
        s.dark_mode
    };
    let c = theme::colors(dark);
    let k = theme::build_kit(dark);
    let mut layer = Vec::new();

    let body = col()
        .key("app-shell")
        .w_full()
        .h_full()
        .min_h(0.0)
        .fill(c.page_bg)
        .child(top_bar(s, &k, c, dark, &mut layer))
        .child(hairline(c.hairline).w_full())
        .child(
            row()
                .key("workspace")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(sidebar(s, &k, c))
                .child(el().w(1.0).h_full().fill(c.hairline))
                .child(main_content(s, &k, c, &mut layer)),
        )
        .child(hairline(c.hairline).w_full())
        .child(footer_bar(&k, c));

    root(body, layer)
}

fn footer_bar(k: &Kit, c: Colors) -> El {
    let kofi_link = row()
        .key("footer-kofi")
        .role("link")
        .label("Support on Ko-fi")
        .help("Support on Ko-fi")
        .focusable(true)
        .h(24.0)
        .px(6.0)
        .radius(6.0)
        .center()
        .hover_fill(c.text.alpha(0.06))
        .cursor(rune::Cursor::Pointer)
        .on_press(|_: &mut AppState, tx: &mut Tx| {
            let _ = tx.open_url("https://ko-fi.com/F7J22B3NTP");
        })
        .child(icon(&theme::KOFI, 15.0).color(c.kofi));

    let site_link = row()
        .key("footer-site")
        .role("link")
        .label("ahmedfayaz.com")
        .help("Visit ahmedfayaz.com")
        .focusable(true)
        .h(24.0)
        .px(6.0)
        .gap(6.0)
        .radius(6.0)
        .center_y()
        .hover_fill(c.text.alpha(0.06))
        .cursor(rune::Cursor::Pointer)
        .on_press(|_: &mut AppState, tx: &mut Tx| {
            let _ = tx.open_url("https://ahmedfayaz.com");
        })
        .child(
            text("ahmedfayaz.com")
                .font(ui_style(k, 12.0, 400.0))
                .color(c.text_secondary)
                .single_line(),
        )
        .child(icon(&theme::EXTERNAL_LINK, 13.0).color(c.text_muted));

    row()
        .key("footer-bar")
        .w_full()
        .h(32.0)
        .px(16.0)
        .center_y()
        .gap(12.0)
        .fill(c.rail_bg)
        .child(spacer())
        .child(kofi_link)
        .child(site_link)
}

fn top_bar(s: &AppState, k: &Kit, c: Colors, dark: bool, layer: &mut Vec<El>) -> El {
    let active = s.status.is_active();
    let st = if active {
        rune_kit_core::State::Disabled
    } else {
        rune_kit_core::State::Rest
    };

    let brand = row()
        .key("brand")
        .center_y()
        .gap(8.0)
        .child(icon(&theme::PULSE, 16.0).color(c.accent))
        .child(
            text("Pulse")
                .font(ui_style(k, 16.0, 600.0))
                .color(c.text)
                .single_line(),
        );

    let mode_toggle = SegmentedControl::new(&["Internet", "Client", "Server"], Some(s.mode.index()))
        .key("mode-toggle")
        .label("Operating mode")
        .width(Some(216.0))
        .flat()
        .segment_state(0, st)
        .segment_state(1, st)
        .segment_state(2, st)
        .on_pick(|s: &mut AppState, i, _| {
            if !s.status.is_active() {
                s.mode = AppMode::from_index(i);
                s.select_open = None;
                s.error_banner = None;
            }
        })
        .build(k);

    let center_controls = if s.mode == AppMode::Internet {
        let server_labels: Vec<String> = s
            .servers
            .iter()
            .take(40)
            .map(|srv| srv.display_label())
            .collect();
        let current_label = s.selected_server().display_label();
        let server_sel = Select::new("server-select", &server_labels)
            .appearance(SelectAppearance::Field)
            .fill()
            .max_height(320.0)
            .label("Speed test server")
            .current(Some(current_label.as_str()))
            .open(s.select_open == Some("server"))
            .state(st)
            .on_toggle(|s: &mut AppState| {
                s.select_open = if s.select_open == Some("server") {
                    None
                } else {
                    Some("server")
                };
            })
            .on_close(|s: &mut AppState| s.select_open = None)
            .on_choose(|s: &mut AppState, val: &str, _| {
                if let Some(i) = s
                    .servers
                    .iter()
                    .position(|srv| srv.display_label() == val)
                {
                    s.select_server(i);
                }
                s.select_open = None;
            })
            .build(k, layer);

        row()
            .center_y()
            .gap(8.0)
            .child(mode_toggle)
            .child(el().w(248.0).child(server_sel))
    } else {
        let host_input = TextInput::new(&s.host)
            .label("Target host")
            .placeholder("Host or IP")
            .width(Some(176.0))
            .height(32.0)
            .state(if s.mode == AppMode::Server || active {
                rune_kit_core::State::Disabled
            } else {
                rune_kit_core::State::Rest
            })
            .on_edit(|s: &mut AppState| &mut s.host)
            .on_submit(|s: &mut AppState, tx: &mut Tx| s.start_or_stop(tx))
            .build(k);

        let port_input = TextInput::new(&s.port)
            .label("Port")
            .placeholder("5201")
            .width(Some(68.0))
            .height(32.0)
            .state(st)
            .on_edit(|s: &mut AppState| &mut s.port)
            .on_submit(|s: &mut AppState, tx: &mut Tx| s.start_or_stop(tx))
            .build(k);

        row()
            .center_y()
            .gap(8.0)
            .child(mode_toggle)
            .child(host_input)
            .child(port_input)
    };

    let cta_label = if active {
        "Stop"
    } else if s.mode == AppMode::Server {
        "Start listener"
    } else {
        "Start test"
    };
    let cta_icon = if active { &theme::STOP } else { &theme::PLAY };
    let cta_skin = if active {
        ButtonSkin::for_variant(k, ButtonVariant::Neutral)
            .fill(c.danger)
            .ink(Color::WHITE)
            .icon(Color::WHITE)
    } else {
        ButtonSkin::for_variant(k, ButtonVariant::Contrast)
            .fill(c.primary_fill)
            .ink(c.primary_ink)
            .icon(c.primary_ink)
    };
    let cta = Button::new(cta_label)
        .icon(cta_icon)
        .control_size(ControlSize::ExtraLarge)
        .skin(cta_skin)
        .on_press(|s: &mut AppState, tx: &mut Tx| s.start_or_stop(tx))
        .build(k);

    let privacy_btn = IconButton::new(if s.privacy_mode {
        &theme::EYE_OFF
    } else {
        &theme::EYE
    })
    .variant(IconButtonVariant::Outline)
    .control_size(ControlSize::ExtraLarge)
    .pressed(s.privacy_mode)
    .label(if s.privacy_mode {
        "Disable privacy mode"
    } else {
        "Enable privacy mode"
    })
    .help(if s.privacy_mode {
        "Privacy mode on (click to show IP/ISP)"
    } else {
        "Privacy mode (redact IP, ISP, location)"
    })
    .on_press(|s: &mut AppState| s.toggle_privacy())
    .build(k);

    let theme_btn = IconButton::new(if dark { &theme::SUN } else { &theme::MOON })
        .variant(IconButtonVariant::Outline)
        .control_size(ControlSize::ExtraLarge)
        .label(if dark {
            "Switch to light theme"
        } else {
            "Switch to dark theme"
        })
        .help(if dark { "Light mode" } else { "Dark mode" })
        .on_press(|s: &mut AppState, tx: &mut Tx| s.toggle_theme(tx))
        .build(k);

    row()
        .key("top-bar")
        .w_full()
        .h(56.0)
        .px(24.0)
        .center_y()
        .gap(16.0)
        .fill(c.rail_bg)
        .child(brand)
        .child(spacer())
        .child(center_controls)
        .child(spacer())
        .child(
            row()
                .center_y()
                .gap(8.0)
                .child(cta)
                .child(privacy_btn)
                .child(theme_btn),
        )
}

fn sidebar(s: &AppState, k: &Kit, c: Colors) -> El {
    let nav_section = col()
        .key("nav-section")
        .w_full()
        .gap(4.0)
        .child(nav_row(
            "nav-monitor",
            &theme::MONITOR,
            "Monitor",
            None,
            s.tab == NavTab::Monitor,
            k,
            c,
            NavTab::Monitor,
        ))
        .child(nav_row(
            "nav-parameters",
            &theme::SLIDERS,
            "Parameters",
            None,
            s.tab == NavTab::Parameters,
            k,
            c,
            NavTab::Parameters,
        ))
        .child(nav_row(
            "nav-history",
            &theme::HISTORY,
            "History",
            (!s.history.runs.is_empty()).then(|| s.history.runs.len().to_string()),
            s.tab == NavTab::History,
            k,
            c,
            NavTab::History,
        ))
        .child(nav_row(
            "nav-diagnostics",
            &theme::SHIELD_CHECK,
            "Diagnostics",
            None,
            s.tab == NavTab::Diagnostics,
            k,
            c,
            NavTab::Diagnostics,
        ))
        .child(nav_row(
            "nav-console",
            &theme::TERMINAL,
            "Console",
            (!s.logs.is_empty()).then(|| s.logs.len().to_string()),
            s.tab == NavTab::Console,
            k,
            c,
            NavTab::Console,
        ));

    let mut rail = col()
        .key("sidebar")
        .role("navigation")
        .label("Primary navigation")
        .w(240.0)
        .h_full()
        .min_h(0.0)
        .padding(16.0)
        .fill(c.rail_bg)
        .child(nav_section);

    match s.mode {
        AppMode::Internet => {
            let mut list = col().w_full().gap(4.0);
            let icons = [&theme::BOLT, &theme::WAVE, &theme::WIFI];
            let keys = ["internet-quick", "internet-std", "internet-ext"];
            for (i, p) in SIZE_PRESETS.iter().enumerate() {
                list = list.child(internet_preset_row(
                    keys[i],
                    icons[i],
                    p.label,
                    p.detail,
                    s.internet_preset_idx == i,
                    s.status.is_active(),
                    k,
                    c,
                    i,
                ));
            }
            rail = rail
                .child(el().h(24.0))
                .child(
                    text("Presets")
                        .font(ui_style(k, 12.0, 500.0))
                        .color(c.text_muted)
                        .px(8.0)
                        .pb(8.0),
                )
                .child(list);
        }
        AppMode::Client => {
            rail = rail
                .child(el().h(24.0))
                .child(
                    text("Presets")
                        .font(ui_style(k, 12.0, 500.0))
                        .color(c.text_muted)
                        .px(8.0)
                        .pb(8.0),
                )
                .child(
                    col()
                        .w_full()
                        .gap(4.0)
                        .child(preset_row(
                            "preset-max",
                            &theme::BOLT,
                            "Max speed",
                            "TCP · 4 streams · 10s",
                            s.active_preset == Some(Preset::MaxSpeed),
                            s.status.is_active(),
                            k,
                            c,
                            Preset::MaxSpeed,
                        ))
                        .child(preset_row(
                            "preset-voip",
                            &theme::WAVE,
                            "VoIP & gaming",
                            "UDP · 10 Mbps · bidir",
                            s.active_preset == Some(Preset::VoipGaming),
                            s.status.is_active(),
                            k,
                            c,
                            Preset::VoipGaming,
                        ))
                        .child(preset_row(
                            "preset-wifi",
                            &theme::WIFI,
                            "Wi-Fi roaming",
                            "TCP · 1 stream · 30s",
                            s.active_preset == Some(Preset::WifiRoaming),
                            s.status.is_active(),
                            k,
                            c,
                            Preset::WifiRoaming,
                        )),
                );
        }
        AppMode::Server => {}
    }

    let can_export = s.last_report.is_some();
    let export_group = col()
        .key("export-section")
        .w_full()
        .gap(8.0)
        .child(hairline(c.hairline).w_full())
        .child(
            row()
                .center_y()
                .gap(8.0)
                .px(4.0)
                .child(icon(&theme::DOWNLOAD, 14.0).color(c.text_muted))
                .child(
                    text("Export report")
                        .font(ui_style(k, 12.0, 500.0))
                        .color(c.text_muted),
                ),
        )
        .child(
            row()
                .w_full()
                .gap(4.0)
                .child(export_btn("PDF", "pdf", can_export, k))
                .child(export_btn("CSV", "csv", can_export, k))
                .child(export_btn("TXT", "txt", can_export, k)),
        );

    rail.child(spacer()).child(export_group)
}

fn export_btn(label: &str, ext: &'static str, enabled: bool, k: &Kit) -> El {
    Button::new(label)
        .variant(ButtonVariant::Outline)
        .control_size(ControlSize::Large)
        .disabled(!enabled)
        .on_press(move |s: &mut AppState| s.export_report(ext))
        .build(k)
        .grow(1.0)
        .shrink()
}

#[allow(clippy::too_many_arguments)]
fn nav_row(
    key: &'static str,
    ic: &'static Icon,
    label: &'static str,
    count: Option<String>,
    active: bool,
    k: &Kit,
    c: Colors,
    target: NavTab,
) -> El {
    let fg = if active { c.text } else { c.text_secondary };
    let mut r = row()
        .key(key)
        .role("tab")
        .label(label)
        .a11y_selected(active)
        .focusable(true)
        .w_full()
        .h(36.0)
        .px(8.0)
        .gap(8.0)
        .center_y()
        .radius(8.0)
        .fill(if active {
            c.raised_bg
        } else {
            Color::TRANSPARENT
        })
        .hover_fill(if active {
            c.raised_bg
        } else {
            c.text.alpha(0.05)
        })
        .cursor(rune::Cursor::Pointer)
        .on_press(move |s: &mut AppState| {
            s.tab = target;
            s.select_open = None;
            if target == NavTab::Diagnostics && s.doctor_report.is_none() && !s.doctor_running {
                s.run_doctor();
            }
        })
        .child(
            el().size(18.0, 18.0)
                .center()
                .child(icon(ic, 16.0).color(if active { c.accent } else { c.text_muted })),
        )
        .child(
            text(label)
                .font(ui_style(k, 14.0, if active { 500.0 } else { 400.0 }))
                .color(fg)
                .single_line(),
        );

    if active {
        r = r.border(1.0, c.hairline_strong);
    }
    if let Some(n) = count {
        r = r
            .child(spacer())
            .child(text(n).font(mono_style(k, 12.0)).color(c.text_muted));
    }
    r
}

#[allow(clippy::too_many_arguments)]
fn internet_preset_row(
    key: &'static str,
    ic: &'static Icon,
    title: &'static str,
    detail: &'static str,
    active: bool,
    disabled: bool,
    k: &Kit,
    c: Colors,
    idx: usize,
) -> El {
    let mut row_el = selectable_preset_shell(key, ic, title, detail, active, disabled, k, c);
    if !disabled {
        row_el = row_el.on_press(move |s: &mut AppState| {
            s.apply_internet_preset(idx);
            s.tab = NavTab::Monitor;
        });
    }
    row_el
}

#[allow(clippy::too_many_arguments)]
fn preset_row(
    key: &'static str,
    ic: &'static Icon,
    title: &'static str,
    detail: &'static str,
    active: bool,
    disabled: bool,
    k: &Kit,
    c: Colors,
    preset: Preset,
) -> El {
    let mut row_el = selectable_preset_shell(key, ic, title, detail, active, disabled, k, c);
    if !disabled {
        row_el = row_el.on_press(move |s: &mut AppState| {
            s.apply_preset(preset);
            s.tab = NavTab::Monitor;
        });
    }
    row_el
}

#[allow(clippy::too_many_arguments)]
fn selectable_preset_shell(
    key: &'static str,
    ic: &'static Icon,
    title: &'static str,
    detail: &'static str,
    active: bool,
    disabled: bool,
    k: &Kit,
    c: Colors,
) -> El {
    let mut row_el = row()
        .key(key)
        .role("button")
        .label(title)
        .focusable(!disabled)
        .disabled(disabled)
        .w_full()
        .px(8.0)
        .py(8.0)
        .gap(8.0)
        .items_start()
        .radius(8.0)
        .fill(if active {
            c.raised_bg
        } else {
            Color::TRANSPARENT
        })
        .hover_fill(if disabled {
            Color::TRANSPARENT
        } else if active {
            c.raised_bg
        } else {
            c.text.alpha(0.05)
        })
        .cursor(if disabled {
            rune::Cursor::Default
        } else {
            rune::Cursor::Pointer
        })
        .child(
            el().size(18.0, 20.0)
                .center()
                .child(icon(ic, 16.0).color(if active { c.accent } else { c.text_muted })),
        )
        .child(
            col()
                .gap(2.0)
                .shrink()
                .min_w(0.0)
                .child(
                    text(title)
                        .font(ui_style(k, 13.0, if active { 500.0 } else { 400.0 }))
                        .color(if active { c.text } else { c.text_secondary })
                        .single_line(),
                )
                .child(
                    text(detail)
                        .font(mono_style(k, 11.0))
                        .color(c.text_muted)
                        .single_line(),
                ),
        );

    if active {
        row_el = row_el.border(1.0, c.hairline_strong);
    }
    row_el
}

fn main_content(s: &AppState, k: &Kit, c: Colors, layer: &mut Vec<El>) -> El {
    let body = match s.tab {
        NavTab::Monitor => monitor_view(s, k, c),
        NavTab::Parameters => parameters_view(s, k, c, layer),
        NavTab::History => history_view(s, k, c),
        NavTab::Diagnostics => diagnostics_view(s, k, c),
        NavTab::Console => console_view(s, k, c),
    };

    col()
        .key("main-content")
        .role("main")
        .grow(1.0)
        .shrink()
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .padding(24.0)
        .gap(20.0)
        .child(body)
}

fn monitor_view(s: &AppState, k: &Kit, c: Colors) -> El {
    let status_dot_color = match s.status {
        RunStatus::Running | RunStatus::Listening => c.accent,
        RunStatus::Complete => c.positive,
        RunStatus::Stopping => c.warning,
        RunStatus::Error => c.danger,
        RunStatus::Idle => c.text_muted,
    };

    let status_text = if s.mode == AppMode::Internet && s.status == RunStatus::Running {
        s.internet_phase.label()
    } else {
        s.status.label()
    };

    let strip = row()
        .key("telemetry-strip")
        .w_full()
        .h(32.0)
        .center_y()
        .gap(12.0)
        .child(
            row()
                .center_y()
                .gap(8.0)
                .shrink()
                .min_w(0.0)
                .child(el().size(8.0, 8.0).radius(4.0).fill(status_dot_color))
                .child(
                    text(status_text)
                        .font(ui_style(k, 13.0, 500.0))
                        .color(c.text)
                        .single_line(),
                )
                .child(text("·").font(mono_style(k, 12.0)).color(c.text_muted))
                .child(
                    text(s.telemetry_summary_line())
                        .font(mono_style(k, 12.0))
                        .color(c.text_secondary)
                        .truncate(),
                ),
        )
        .child(spacer())
        .child(
            SegmentedControl::new(&["Meter", "Graph"], Some(usize::from(s.graph_mode)))
                .key("stage-mode")
                .label("Telemetry view")
                .icons(&[Some(&theme::GAUGE), Some(&theme::CHART)])
                .width(Some(168.0))
                .flat()
                .on_pick(|s: &mut AppState, i, _| s.graph_mode = i == 1)
                .build(k),
        );

    let stage = if s.graph_mode {
        graph_stage(s, k, c)
    } else {
        meter_stage(s, k, c)
    };

    let metrics_strip = if s.mode == AppMode::Internet {
        internet_metrics_strip(s, k, c)
    } else {
        unified_metrics_strip(s, k, c)
    };

    let mut page = col()
        .key("monitor-view")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(20.0)
        .child(strip)
        .child(stage)
        .child(metrics_strip);

    if let Some(err) = &s.error_banner {
        page = page.child(
            Callout::danger()
                .description(err.clone())
                .role("alert")
                .build(k),
        );
    } else if s.live_mbps > 0.0 || s.last_report.is_some() {
        let speed = if s.mode == AppMode::Internet {
            s.down_mbps.max(s.live_mbps)
        } else {
            s.live_mbps
        };
        let (stream, calls, gaming) = readiness_labels(speed, s.jitter_ms, s.loss_percent);
        let summary = if s.mode == AppMode::Internet {
            format!(
                "4K stream: {stream}   ·   Calls: {calls}   ·   Gaming: {gaming}   ·   Bufferbloat: {}",
                s.bufferbloat()
            )
        } else {
            format!("4K stream: {stream}   ·   Calls: {calls}   ·   Gaming: {gaming}")
        };
        page = page.child(
            row()
                .key("readiness-line")
                .w_full()
                .center_y()
                .gap(16.0)
                .child(
                    text(summary)
                        .font(tabular(ui_style(k, 13.0, 400.0)))
                        .color(c.text_secondary),
                ),
        );
    }

    page
}

fn meter_stage(s: &AppState, k: &Kit, c: Colors) -> El {
    let gauge_size = 272.0;
    let display_mbps = if s.mode == AppMode::Internet {
        if s.internet_phase == InternetPhase::Upload {
            s.up_mbps
        } else {
            s.down_mbps.max(s.live_mbps)
        }
    } else {
        s.live_mbps
    };
    let dial = build_dial_shape(gauge_size, display_mbps, c);

    let readout = col()
        .key("meter-readout")
        .size(gauge_size, gauge_size)
        .center()
        .gap(4.0)
        .child(
            text(s.direction_label())
                .font(ui_style(k, 13.0, 400.0))
                .color(c.text_muted),
        )
        .child(
            text(format!("{display_mbps:.1}"))
                .font(metric_num_style(k, 52.0))
                .color(c.text),
        )
        .child(
            text("Mbps")
                .font(mono_style(k, 13.0))
                .color(c.text_secondary),
        );

    let dial_box = el()
        .key("dial-box")
        .size(gauge_size, gauge_size)
        .child(canvas(dial).size(gauge_size, gauge_size))
        .child(el().absolute(0.0, 0.0).child(readout));

    let (stage_status_label, verdict_color) = if s.status == RunStatus::Error {
        ("Error", c.danger)
    } else {
        let color = match s.verdict.overall {
            HealthStatus::Healthy => c.positive,
            HealthStatus::Warning => c.warning,
            HealthStatus::Critical => c.danger,
            HealthStatus::Unknown => c.text_muted,
        };
        (verdict_sentence_label(s.verdict.overall), color)
    };

    let mut stage = col()
        .key("meter-stage")
        .w_full()
        .grow(1.0)
        .min_h(300.0)
        .padding(24.0)
        .center()
        .gap(12.0)
        .radius(14.0)
        .fill(c.card_bg)
        .border(1.0, c.hairline)
        .child(dial_box)
        .child(
            row()
                .center_y()
                .gap(8.0)
                .child(el().size(8.0, 8.0).radius(4.0).fill(verdict_color))
                .child(
                    text(stage_status_label)
                        .font(ui_style(k, 13.0, 500.0))
                        .color(verdict_color),
                )
                .child(text("·").font(ui_style(k, 13.0, 400.0)).color(c.text_muted))
                .child(
                    text(s.status_message.clone())
                        .font(ui_style(k, 13.0, 400.0))
                        .color(c.text_secondary),
                ),
        );

    if s.mode == AppMode::Internet && s.status == RunStatus::Running {
        let bar_w = 240.0;
        let fill_w = (bar_w * s.internet_progress.clamp(0.02, 1.0)).max(4.0);
        stage = stage.child(
            el().w(bar_w)
                .h(3.0)
                .radius(2.0)
                .fill(c.track)
                .child(el().w(fill_w).h(3.0).radius(2.0).fill(c.accent)),
        );
    }

    stage
}

fn graph_stage(s: &AppState, k: &Kit, c: Colors) -> El {
    let (title, live_val, count, is_empty) = if s.mode == AppMode::Internet {
        (
            "Internet throughput".to_string(),
            format!("{:.1} down · {:.1} up Mbps", s.down_mbps, s.up_mbps),
            s.down_samples.len().max(s.up_samples.len()),
            s.down_samples.is_empty() && s.up_samples.is_empty(),
        )
    } else {
        (
            format!("{} throughput", s.direction_label()),
            format!("{:.1} Mbps", s.live_mbps),
            s.samples_mbps.len(),
            s.samples_mbps.is_empty(),
        )
    };

    let header = row()
        .w_full()
        .center_y()
        .justify_between()
        .child(
            row()
                .center_y()
                .gap(8.0)
                .child(text(title).font(ui_style(k, 14.0, 500.0)).color(c.text))
                .child(text(live_val).font(mono_style(k, 13.0)).color(c.accent)),
        )
        .child(
            text(format!("{count} samples"))
                .font(mono_style(k, 12.0))
                .color(c.text_muted),
        );

    let plot = if is_empty {
        col()
            .w_full()
            .grow(1.0)
            .min_h(220.0)
            .center()
            .gap(8.0)
            .child(icon(&theme::CHART, 18.0).color(c.text_muted))
            .child(
                text("Press Start test to plot live throughput")
                    .font(ui_style(k, 14.0, 400.0))
                    .color(c.text_muted),
            )
    } else if s.mode == AppMode::Internet {
        let len = s.down_samples.len().max(s.up_samples.len());
        let labels: Vec<String> = if s.sample_labels.len() >= len {
            s.sample_labels[..len].to_vec()
        } else {
            (1..=len).map(|i| format!("{:.1}s", i as f32 * 0.12)).collect()
        };
        let mut chart = LineChart::new("internet-chart")
            .label("Download and upload throughput over time")
            .labels(labels)
            .height(268.0)
            .line_width(2.0)
            .format(|v| format!("{v:.0} Mbps"))
            .hovered(s.chart_hover)
            .on_hover(|s: &mut AppState, i| s.chart_hover = i);
        if !s.down_samples.is_empty() {
            chart = chart.series_colored("Download", s.down_samples.clone(), c.accent);
        }
        if !s.up_samples.is_empty() {
            chart = chart.series_colored("Upload", s.up_samples.clone(), c.text_secondary);
        }
        chart.build(k)
    } else {
        LineChart::new("throughput-chart")
            .label("Live throughput over time")
            .labels(s.sample_labels.clone())
            .series_colored("Throughput", s.samples_mbps.clone(), c.accent)
            .height(268.0)
            .line_width(2.0)
            .format(|v| format!("{v:.0} Mbps"))
            .hovered(s.chart_hover)
            .on_hover(|s: &mut AppState, i| s.chart_hover = i)
            .build(k)
    };

    col()
        .key("graph-stage")
        .w_full()
        .grow(1.0)
        .min_h(300.0)
        .padding(24.0)
        .gap(16.0)
        .radius(14.0)
        .fill(c.card_bg)
        .border(1.0, c.hairline)
        .child(header)
        .child(plot)
}

/// Draws a calm, calibrated 240° radial meter with neutral ticks and one solid accent arc.
fn build_dial_shape(size: f32, mbps: f64, c: Colors) -> Shape {
    let cx = size * 0.5;
    let cy = size * 0.5;
    let r = size * 0.42;
    let start_deg = 150.0_f32;
    let span_deg = 240.0_f32;

    let arc_path = |frac: f32| -> Path {
        let steps = (frac * 64.0).max(2.0) as usize;
        let mut p = Path::new();
        for i in 0..=steps {
            let deg = start_deg + (i as f32 / steps as f32) * span_deg * frac;
            let rad = deg * PI / 180.0;
            let pt = [cx + r * rad.cos(), cy + r * rad.sin()];
            p = if i == 0 { p.move_to(pt) } else { p.line_to(pt) };
        }
        p
    };

    let mut shape = Shape::new()
        .view_box(size, size)
        .stroke_path(&arc_path(1.0), 8.0, LineCap::Round, c.track);

    for i in 0..=24 {
        let frac = i as f32 / 24.0;
        let deg = start_deg + frac * span_deg;
        let rad = deg * PI / 180.0;
        let r_out = r - 12.0;
        let r_in = if i % 4 == 0 { r - 22.0 } else { r - 17.0 };
        let p0 = [cx + r_in * rad.cos(), cy + r_in * rad.sin()];
        let p1 = [cx + r_out * rad.cos(), cy + r_out * rad.sin()];
        let w = if i % 4 == 0 { 1.5 } else { 1.0 };
        shape = shape.line(p0, p1, w, LineCap::Round, c.tick);
    }

    if mbps > 0.05 {
        let frac = ((1.0 + mbps).log10() / (1.0 + 2000.0_f64).log10()).clamp(0.02, 1.0) as f32;
        shape = shape.stroke_path(&arc_path(frac), 8.0, LineCap::Round, c.accent);
    }

    shape
}

fn internet_metrics_strip(s: &AppState, k: &Kit, c: Colors) -> El {
    let dl_val = if s.down_mbps > 0.0 {
        format!("{:.1} Mbps", s.down_mbps)
    } else {
        "—".into()
    };
    let dl_sub = match s.down_loaded_ms {
        Some(ms) => format!("Loaded {ms:.1} ms"),
        None => "Idle download".into(),
    };

    let ul_val = if s.up_mbps > 0.0 {
        format!("{:.1} Mbps", s.up_mbps)
    } else {
        "—".into()
    };
    let ul_sub = match s.up_loaded_ms {
        Some(ms) => format!("Loaded {ms:.1} ms"),
        None => "Idle upload".into(),
    };

    let ping_val = s.ping_ms.map_or("—".into(), |v| format!("{v:.1} ms"));
    let ping_sub = match (s.ping_min_ms, s.ping_max_ms) {
        (Some(mn), Some(mx)) => format!("Min–max {mn:.0}–{mx:.0} ms"),
        _ => "Idle median RTT".into(),
    };

    let jit_val = s.jitter_ms.map_or("—".into(), |v| format!("{v:.1} ms"));
    let loss_sub = match (s.loss_percent, s.loss_source.as_deref()) {
        (Some(l), Some(src)) => format!("Loss {l:.1}% ({src})"),
        (Some(l), None) => format!("Loss {l:.1}%"),
        _ => "Packet loss".into(),
    };

    row()
        .key("metrics-strip")
        .w_full()
        .h(96.0)
        .radius(12.0)
        .fill(c.card_bg)
        .border(1.0, c.hairline)
        .child(metric_cell("Download", &dl_val, &dl_sub, k, c))
        .child(el().w(1.0).h_full().fill(c.hairline))
        .child(metric_cell("Upload", &ul_val, &ul_sub, k, c))
        .child(el().w(1.0).h_full().fill(c.hairline))
        .child(metric_cell("Latency", &ping_val, &ping_sub, k, c))
        .child(el().w(1.0).h_full().fill(c.hairline))
        .child(metric_cell("Jitter", &jit_val, &loss_sub, k, c))
}

fn unified_metrics_strip(s: &AppState, k: &Kit, c: Colors) -> El {
    let is_udp = s.protocol_idx == 1;
    let avg_sub = format!("Avg {:.1} Mbps", s.avg_mbps);
    let peak_val = format!("{:.1} Mbps", s.peak_mbps);

    let (ret_val, ret_sub) = if is_udp {
        ("N/A".to_string(), "TCP only")
    } else {
        (
            s.retransmits.map_or("—".to_string(), |v| v.to_string()),
            "TCP retries",
        )
    };
    let (jit_val, jit_sub) = if is_udp {
        (
            s.jitter_ms
                .map_or("0.00 ms".to_string(), |v| format!("{v:.2} ms")),
            "Arrival variance",
        )
    } else {
        ("N/A".to_string(), "Switch to UDP")
    };
    let (loss_val, loss_sub) = if is_udp {
        (
            s.loss_percent
                .map_or("0.00%".to_string(), |v| format!("{v:.2}%")),
            "Dropped packets",
        )
    } else {
        ("N/A".to_string(), "Switch to UDP")
    };

    row()
        .key("metrics-strip")
        .w_full()
        .h(96.0)
        .radius(12.0)
        .fill(c.card_bg)
        .border(1.0, c.hairline)
        .child(metric_cell("Peak speed", &peak_val, &avg_sub, k, c))
        .child(el().w(1.0).h_full().fill(c.hairline))
        .child(metric_cell("Retransmits", &ret_val, ret_sub, k, c))
        .child(el().w(1.0).h_full().fill(c.hairline))
        .child(metric_cell("Jitter", &jit_val, jit_sub, k, c))
        .child(el().w(1.0).h_full().fill(c.hairline))
        .child(metric_cell("Packet loss", &loss_val, loss_sub, k, c))
}

fn metric_cell(label: &str, value: &str, caption: &str, k: &Kit, c: Colors) -> El {
    let muted = value == "N/A" || value == "—";
    col()
        .grow(1.0)
        .shrink()
        .h_full()
        .justify_center()
        .px(20.0)
        .gap(4.0)
        .child(
            text(label)
                .font(ui_style(k, 12.0, 400.0))
                .color(c.text_muted),
        )
        .child(
            text(value)
                .font(metric_num_style(k, 24.0))
                .color(if muted { c.text_muted } else { c.text }),
        )
        .child(
            text(caption)
                .font(tabular(ui_style(k, 12.0, 400.0)))
                .color(c.text_muted),
        )
}

fn diagnostics_view(s: &AppState, k: &Kit, c: Colors) -> El {
    let meta = s.visible_meta();
    let copy_payload = s
        .doctor_report
        .as_ref()
        .map(|r| r.to_text())
        .unwrap_or_default();

    let profile_card = col()
        .w_full()
        .padding(20.0)
        .gap(12.0)
        .radius(12.0)
        .fill(c.card_bg)
        .border(1.0, c.hairline)
        .child(
            text("Connection profile")
                .font(ui_style(k, 14.0, 500.0))
                .color(c.text),
        )
        .child(kv_pair("ISP", &meta.isp_display(), "Location", &meta.location, k, c))
        .child(kv_pair("Public IP", &meta.public_ip, "LAN IP", &meta.lan_ip, k, c))
        .child(kv_pair(
            "Interface",
            &meta.iface_summary,
            "VPN",
            if meta.vpn_name.is_empty() {
                "None"
            } else {
                &meta.vpn_name
            },
            k,
            c,
        ))
        .child(kv_pair(
            "Edge node",
            &meta.colo_display,
            "Server",
            &meta.edge_server,
            k,
            c,
        ));

    let checks_card = if s.doctor_running {
        col()
            .w_full()
            .padding(24.0)
            .center()
            .radius(12.0)
            .fill(c.card_bg)
            .border(1.0, c.hairline)
            .child(
                text("Running diagnostics...")
                    .font(ui_style(k, 14.0, 400.0))
                    .color(c.text_muted),
            )
    } else if let Some(rep) = &s.doctor_report {
        let mut list = col()
            .w_full()
            .radius(12.0)
            .fill(c.card_bg)
            .border(1.0, c.hairline);
        for (i, chk) in rep.checks.iter().enumerate() {
            if i > 0 {
                list = list.child(hairline(c.hairline).w_full());
            }
            let dot_color = match chk.status {
                DoctorStatus::Ok => c.positive,
                DoctorStatus::Warn => c.warning,
                DoctorStatus::Fail => c.danger,
                DoctorStatus::Skip => c.text_muted,
            };
            list = list.child(
                row()
                    .w_full()
                    .h(40.0)
                    .px(20.0)
                    .center_y()
                    .gap(12.0)
                    .child(el().size(8.0, 8.0).radius(4.0).fill(dot_color))
                    .child(
                        text(chk.name.clone())
                            .font(ui_style(k, 13.0, 500.0))
                            .color(c.text)
                            .w(140.0),
                    )
                    .child(
                        text(chk.status.label())
                            .font(mono_style(k, 12.0))
                            .color(dot_color)
                            .w(56.0),
                    )
                    .child(
                        text(chk.detail.clone())
                            .font(mono_style(k, 12.0))
                            .color(c.text_secondary)
                            .truncate()
                            .grow(1.0)
                            .shrink(),
                    ),
            );
        }
        list
    } else {
        col()
            .w_full()
            .padding(24.0)
            .center()
            .radius(12.0)
            .fill(c.card_bg)
            .border(1.0, c.hairline)
            .child(
                text("Press Run checks to inspect TLS, DNS, interface, and server reachability")
                    .font(ui_style(k, 14.0, 400.0))
                    .color(c.text_muted),
            )
    };

    col()
        .key("diagnostics-view")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(16.0)
        .child(
            row()
                .w_full()
                .center_y()
                .justify_between()
                .child(text("Diagnostics").font(ui_style(k, 20.0, 500.0)).color(c.text))
                .child(
                    row()
                        .gap(8.0)
                        .child(
                            Button::new("Copy")
                                .icon(&theme::COPY)
                                .variant(ButtonVariant::Outline)
                                .control_size(ControlSize::Large)
                                .disabled(s.doctor_report.is_none())
                                .on_press(move |_: &mut AppState, tx: &mut Tx| {
                                    tx.copy(&copy_payload);
                                })
                                .build(k),
                        )
                        .child(
                            Button::new("Run checks")
                                .icon(&theme::REFRESH)
                                .variant(ButtonVariant::Outline)
                                .control_size(ControlSize::Large)
                                .disabled(s.doctor_running)
                                .on_press(|s: &mut AppState| s.run_doctor())
                                .build(k),
                        ),
                ),
        )
        .child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec { stick_bottom: false })
                .gap(16.0)
                .child(profile_card)
                .child(checks_card),
        )
}

fn kv_pair(l_key: &str, l_val: &str, r_key: &str, r_val: &str, k: &Kit, c: Colors) -> El {
    row()
        .w_full()
        .gap(16.0)
        .child(
            row()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(8.0)
                .child(
                    text(l_key)
                        .font(ui_style(k, 12.0, 400.0))
                        .color(c.text_muted)
                        .w(88.0),
                )
                .child(
                    text(l_val)
                        .font(mono_style(k, 12.0))
                        .color(c.text)
                        .truncate()
                        .grow(1.0)
                        .shrink(),
                ),
        )
        .child(
            row()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(8.0)
                .child(
                    text(r_key)
                        .font(ui_style(k, 12.0, 400.0))
                        .color(c.text_muted)
                        .w(88.0),
                )
                .child(
                    text(r_val)
                        .font(mono_style(k, 12.0))
                        .color(c.text)
                        .truncate()
                        .grow(1.0)
                        .shrink(),
                ),
        )
}

fn parameters_view(s: &AppState, k: &Kit, c: Colors, layer: &mut Vec<El>) -> El {
    let active = s.status.is_active();
    let st = if active {
        rune_kit_core::State::Disabled
    } else {
        rune_kit_core::State::Rest
    };

    let internet_card = col()
        .w_full()
        .padding(20.0)
        .gap(16.0)
        .radius(12.0)
        .fill(c.card_bg)
        .border(1.0, c.hairline)
        .child(
            text("Internet speed test")
                .font(ui_style(k, 14.0, 500.0))
                .color(c.text),
        )
        .child(form_pair(
            Field::new()
                .label("Phase duration seconds (2–60)")
                .control(
                    TextInput::new(&s.internet_duration)
                        .label("Internet phase duration")
                        .width(None)
                        .state(st)
                        .on_edit(|s: &mut AppState| &mut s.internet_duration)
                        .build(k),
                )
                .build(k),
            Field::new()
                .label("Parallel streams (empty = adaptive)")
                .control(
                    TextInput::new(&s.internet_streams)
                        .label("Internet streams")
                        .placeholder("Auto (2–8)")
                        .width(None)
                        .state(st)
                        .on_edit(|s: &mut AppState| &mut s.internet_streams)
                        .build(k),
                )
                .build(k),
        ))
        .child(form_pair(
            Field::new()
                .label("Download safety cap MB (10–10000)")
                .control(
                    TextInput::new(&s.internet_max_mb)
                        .label("Safety cap MB")
                        .width(None)
                        .state(st)
                        .on_edit(|s: &mut AppState| &mut s.internet_max_mb)
                        .build(k),
                )
                .build(k),
            Field::new()
                .label("Expected edge IATA (optional warning)")
                .control(
                    TextInput::new(&s.expected_edge)
                        .label("Expected edge IATA")
                        .placeholder("e.g. SIN, BOM, FRA")
                        .width(None)
                        .state(st)
                        .on_edit(|s: &mut AppState| &mut s.expected_edge)
                        .build(k),
                )
                .build(k),
        ));

    let dir_sel = Select::new("direction", &DIRECTIONS)
        .appearance(SelectAppearance::Field)
        .fill()
        .label("Direction")
        .current(Some(DIRECTIONS[s.direction_idx]))
        .open(s.select_open == Some("direction"))
        .state(st)
        .on_toggle(|s: &mut AppState| {
            s.select_open = if s.select_open == Some("direction") {
                None
            } else {
                Some("direction")
            };
        })
        .on_close(|s: &mut AppState| s.select_open = None)
        .on_choose(|s: &mut AppState, val: &str, _| {
            if let Some(i) = DIRECTIONS.iter().position(|&x| x == val) {
                s.direction_idx = i;
                s.active_preset = None;
            }
            s.select_open = None;
        })
        .build(k, layer);

    let proto_sel = Select::new("protocol", &PROTOCOLS)
        .appearance(SelectAppearance::Field)
        .fill()
        .label("Protocol")
        .current(Some(PROTOCOLS[s.protocol_idx]))
        .open(s.select_open == Some("protocol"))
        .state(st)
        .on_toggle(|s: &mut AppState| {
            s.select_open = if s.select_open == Some("protocol") {
                None
            } else {
                Some("protocol")
            };
        })
        .on_close(|s: &mut AppState| s.select_open = None)
        .on_choose(|s: &mut AppState, val: &str, _| {
            if let Some(i) = PROTOCOLS.iter().position(|&x| x == val) {
                s.protocol_idx = i;
                s.active_preset = None;
            }
            s.select_open = None;
        })
        .build(k, layer);

    let stop_sel = Select::new("stop-mode", &STOP_MODES)
        .appearance(SelectAppearance::Field)
        .fill()
        .label("Stop condition")
        .current(Some(STOP_MODES[s.stop_mode_idx]))
        .open(s.select_open == Some("stop-mode"))
        .state(st)
        .on_toggle(|s: &mut AppState| {
            s.select_open = if s.select_open == Some("stop-mode") {
                None
            } else {
                Some("stop-mode")
            };
        })
        .on_close(|s: &mut AppState| s.select_open = None)
        .on_choose(|s: &mut AppState, val: &str, _| {
            if let Some(i) = STOP_MODES.iter().position(|&x| x == val) {
                s.stop_mode_idx = i;
                s.active_preset = None;
            }
            s.select_open = None;
        })
        .build(k, layer);

    let cong_sel = Select::new("congestion", &CONGESTION_ALGOS)
        .appearance(SelectAppearance::Field)
        .fill()
        .label("TCP congestion algorithm")
        .current(Some(CONGESTION_ALGOS[s.congestion_idx]))
        .open(s.select_open == Some("congestion"))
        .state(st)
        .on_toggle(|s: &mut AppState| {
            s.select_open = if s.select_open == Some("congestion") {
                None
            } else {
                Some("congestion")
            };
        })
        .on_close(|s: &mut AppState| s.select_open = None)
        .on_choose(|s: &mut AppState, val: &str, _| {
            if let Some(i) = CONGESTION_ALGOS.iter().position(|&x| x == val) {
                s.congestion_idx = i;
                s.active_preset = None;
            }
            s.select_open = None;
        })
        .build(k, layer);

    let limit_label = match s.stop_mode_idx {
        1 => "Size limit (e.g. 100M, 1.5G)",
        2 => "Block count (-k)",
        _ => "Duration seconds (-t)",
    };

    let form_card = col()
        .w_full()
        .padding(20.0)
        .gap(16.0)
        .radius(12.0)
        .fill(c.card_bg)
        .border(1.0, c.hairline)
        .child(
            text("iPerf3 engine (Client / Server)")
                .font(ui_style(k, 14.0, 500.0))
                .color(c.text),
        )
        .child(form_pair(
            Field::new().label("Direction").control(dir_sel).build(k),
            Field::new().label("Protocol").control(proto_sel).build(k),
        ))
        .child(form_pair(
            Field::new().label("Stop condition").control(stop_sel).build(k),
            Field::new()
                .label(limit_label)
                .control(
                    TextInput::new(&s.duration_val)
                        .label(limit_label)
                        .width(None)
                        .state(st)
                        .on_edit(|s: &mut AppState| &mut s.duration_val)
                        .on_change(|s: &mut AppState, _| s.active_preset = None)
                        .build(k),
                )
                .build(k),
        ))
        .child(form_pair(
            Field::new()
                .label("Parallel streams (-P)")
                .control(
                    TextInput::new(&s.parallel_streams)
                        .label("Parallel streams")
                        .width(None)
                        .state(st)
                        .on_edit(|s: &mut AppState| &mut s.parallel_streams)
                        .on_change(|s: &mut AppState, _| s.active_preset = None)
                        .build(k),
                )
                .build(k),
            Field::new()
                .label("Omit warm-up seconds (-O)")
                .control(
                    TextInput::new(&s.omit_secs)
                        .label("Omit warm-up seconds")
                        .width(None)
                        .state(st)
                        .on_edit(|s: &mut AppState| &mut s.omit_secs)
                        .on_change(|s: &mut AppState, _| s.active_preset = None)
                        .build(k),
                )
                .build(k),
        ))
        .child(form_pair(
            Field::new()
                .label("Report interval seconds (-i)")
                .control(
                    TextInput::new(&s.interval_secs)
                        .label("Report interval")
                        .width(None)
                        .state(st)
                        .on_edit(|s: &mut AppState| &mut s.interval_secs)
                        .on_change(|s: &mut AppState, _| s.active_preset = None)
                        .build(k),
                )
                .build(k),
            Field::new()
                .label("UDP target rate / burst (-b)")
                .control(
                    TextInput::new(&s.udp_bandwidth)
                        .label("UDP target rate")
                        .placeholder("10M or 10M/5")
                        .width(None)
                        .state(st)
                        .on_edit(|s: &mut AppState| &mut s.udp_bandwidth)
                        .on_change(|s: &mut AppState, _| s.active_preset = None)
                        .build(k),
                )
                .build(k),
        ))
        .child(form_pair(
            Field::new()
                .label("Congestion algorithm (-C, Linux)")
                .control(cong_sel)
                .build(k),
            Field::new()
                .label("Socket window (-w)")
                .control(
                    TextInput::new(&s.window_size)
                        .label("Socket window")
                        .placeholder("Auto")
                        .width(None)
                        .state(st)
                        .on_edit(|s: &mut AppState| &mut s.window_size)
                        .on_change(|s: &mut AppState, _| s.active_preset = None)
                        .build(k),
                )
                .build(k),
        ))
        .child(form_pair(
            Field::new()
                .label("TCP MSS (-M)")
                .control(
                    TextInput::new(&s.mss_size)
                        .label("TCP MSS")
                        .placeholder("Auto")
                        .width(None)
                        .state(st)
                        .on_edit(|s: &mut AppState| &mut s.mss_size)
                        .on_change(|s: &mut AppState, _| s.active_preset = None)
                        .build(k),
                )
                .build(k),
            Field::new()
                .label("DSCP / QoS marking (--dscp)")
                .control(
                    TextInput::new(&s.dscp_val)
                        .label("DSCP")
                        .placeholder("EF")
                        .width(None)
                        .state(st)
                        .on_edit(|s: &mut AppState| &mut s.dscp_val)
                        .on_change(|s: &mut AppState, _| s.active_preset = None)
                        .build(k),
                )
                .build(k),
        ))
        .child(form_pair(
            Field::new()
                .label("Bind local interface IP (-B)")
                .control(
                    TextInput::new(&s.bind_ip)
                        .label("Bind IP")
                        .placeholder("Any")
                        .width(None)
                        .state(st)
                        .on_edit(|s: &mut AppState| &mut s.bind_ip)
                        .build(k),
                )
                .build(k),
            Field::new()
                .label("External iperf3 binary (optional)")
                .control(
                    TextInput::new(&s.custom_iperf_path)
                        .label("External iperf3 path")
                        .placeholder("Built-in Rust engine")
                        .width(None)
                        .state(st)
                        .on_edit(|s: &mut AppState| &mut s.custom_iperf_path)
                        .build(k),
                )
                .build(k),
        ))
        .child(hairline(c.hairline).w_full())
        .child(
            Switch::new(s.server_one_off)
                .label("Stop server automatically after one client run (-1)")
                .flat()
                .state(st)
                .on_toggle(|s: &mut AppState| s.server_one_off = !s.server_one_off)
                .build(k),
        );

    let cli = s.build_config().to_cli_string();
    let cli_copy = cli.clone();
    let cli_bar = row()
        .w_full()
        .padding(12.0)
        .gap(12.0)
        .center_y()
        .radius(10.0)
        .fill(c.card_bg)
        .border(1.0, c.hairline)
        .child(
            text(cli)
                .font(mono_style(k, 12.0))
                .color(c.text_secondary)
                .truncate()
                .grow(1.0)
                .shrink(),
        )
        .child(
            Button::new("Copy CLI")
                .icon(&theme::COPY)
                .variant(ButtonVariant::Outline)
                .control_size(ControlSize::Large)
                .on_press(move |_: &mut AppState, tx: &mut Tx| {
                    tx.copy(&cli_copy);
                })
                .build(k),
        );

    col()
        .key("parameters-view")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(16.0)
        .child(text("Parameters").font(ui_style(k, 20.0, 500.0)).color(c.text))
        .child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec { stick_bottom: false })
                .gap(16.0)
                .child(internet_card)
                .child(form_card)
                .child(cli_bar),
        )
}

fn form_pair(left: El, right: El) -> El {
    row()
        .w_full()
        .gap(16.0)
        .child(col().grow(1.0).shrink().min_w(0.0).child(left))
        .child(col().grow(1.0).shrink().min_w(0.0).child(right))
}

fn history_view(s: &AppState, k: &Kit, c: Colors) -> El {
    let mut chips = row().w_full().flex_wrap().gap(8.0);
    for host in &s.history.recent_hosts {
        let host_clone = host.clone();
        let active = s.host.text.trim() == host;
        let label = if s.privacy_mode {
            "Redacted"
        } else {
            host.as_str()
        };
        chips = chips.child(
            Button::new(label)
                .variant(if active {
                    ButtonVariant::Contrast
                } else {
                    ButtonVariant::Outline
                })
                .control_size(ControlSize::Large)
                .on_press(move |s: &mut AppState| {
                    if !s.status.is_active() {
                        crate::state::set_edit(&mut s.host, &host_clone);
                        s.mode = AppMode::Client;
                        s.tab = NavTab::Monitor;
                    }
                })
                .build(k),
        );
    }

    let runs_body = if s.history.runs.is_empty() {
        col()
            .w_full()
            .grow(1.0)
            .center()
            .padding(32.0)
            .child(
                text("No completed tests recorded yet")
                    .font(ui_style(k, 14.0, 400.0))
                    .color(c.text_muted),
            )
    } else {
        let mut list = col().w_full();
        list = list.child(
            row()
                .w_full()
                .h(32.0)
                .px(16.0)
                .center_y()
                .child(
                    text("Endpoint / Server")
                        .font(ui_style(k, 12.0, 500.0))
                        .color(c.text_muted)
                        .grow(2.0)
                        .shrink(),
                )
                .child(
                    text("Type")
                        .font(ui_style(k, 12.0, 500.0))
                        .color(c.text_muted)
                        .w(88.0),
                )
                .child(
                    text("Down / Avg")
                        .font(ui_style(k, 12.0, 500.0))
                        .color(c.text_muted)
                        .w(116.0),
                )
                .child(
                    text("Up / Peak")
                        .font(ui_style(k, 12.0, 500.0))
                        .color(c.text_muted)
                        .w(116.0),
                )
                .child(
                    text("Verdict")
                        .font(ui_style(k, 12.0, 500.0))
                        .color(c.text_muted)
                        .w(88.0),
                ),
        );
        for (i, r) in s.history.runs.iter().enumerate() {
            let verdict_col = match r.health_label.as_str() {
                "HEALTHY" => c.positive,
                "DEGRADED" => c.warning,
                "CRITICAL" => c.danger,
                _ => c.text_muted,
            };
            let endpoint = if s.privacy_mode && r.protocol != "Internet" {
                "Redacted".to_string()
            } else if r.protocol == "Internet" {
                r.host.clone()
            } else {
                format!("{}:{}", r.host, r.port)
            };
            let second_col = r.upload_mbps.unwrap_or(r.peak_mbps);
            list = list.child(hairline(c.hairline).w_full()).child(
                row()
                    .key(format!("run-{i}"))
                    .w_full()
                    .h(40.0)
                    .px(16.0)
                    .center_y()
                    .hover_fill(c.text.alpha(0.03))
                    .child(
                        text(endpoint)
                            .font(mono_style(k, 13.0))
                            .color(c.text)
                            .truncate()
                            .grow(2.0)
                            .shrink(),
                    )
                    .child(
                        text(r.protocol.clone())
                            .font(mono_style(k, 12.0))
                            .color(c.text_secondary)
                            .w(88.0),
                    )
                    .child(
                        text(format!("{:.1} Mbps", r.avg_mbps))
                            .font(mono_style(k, 13.0))
                            .color(c.text)
                            .w(116.0),
                    )
                    .child(
                        text(format!("{second_col:.1} Mbps"))
                            .font(mono_style(k, 13.0))
                            .color(c.text_secondary)
                            .w(116.0),
                    )
                    .child(
                        text(history_verdict_label(&r.health_label))
                            .font(ui_style(k, 12.0, 500.0))
                            .color(verdict_col)
                            .w(88.0),
                    ),
            );
        }
        col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec { stick_bottom: false })
            .child(list)
    };

    col()
        .key("history-view")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(16.0)
        .child(
            row()
                .w_full()
                .center_y()
                .justify_between()
                .child(text("History").font(ui_style(k, 20.0, 500.0)).color(c.text))
                .child(
                    Button::new("Clear history")
                        .icon(&theme::TRASH)
                        .variant(ButtonVariant::Outline)
                        .control_size(ControlSize::Large)
                        .on_press(|s: &mut AppState| s.clear_history())
                        .build(k),
                ),
        )
        .child(
            col()
                .w_full()
                .gap(8.0)
                .child(
                    text("Recent iPerf3 targets")
                        .font(ui_style(k, 12.0, 500.0))
                        .color(c.text_muted),
                )
                .child(chips),
        )
        .child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .radius(12.0)
                .fill(c.card_bg)
                .border(1.0, c.hairline)
                .child(runs_body),
        )
}

fn console_view(s: &AppState, k: &Kit, c: Colors) -> El {
    let joined = s.logs.join("\n");
    let copy_text = joined.clone();
    let log_body = if s.logs.is_empty() {
        col().w_full().grow(1.0).center().child(
            text("No engine output yet")
                .font(ui_style(k, 14.0, 400.0))
                .color(c.text_muted),
        )
    } else {
        col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .padding(16.0)
            .scroll(ScrollSpec { stick_bottom: true })
            .child(
                text(joined)
                    .font(mono_style(k, 12.0))
                    .color(c.text_secondary)
                    .wrap(),
            )
    };

    col()
        .key("console-view")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(16.0)
        .child(
            row()
                .w_full()
                .center_y()
                .justify_between()
                .child(text("Console").font(ui_style(k, 20.0, 500.0)).color(c.text))
                .child(
                    row()
                        .gap(8.0)
                        .child(
                            Button::new("Copy")
                                .icon(&theme::COPY)
                                .variant(ButtonVariant::Outline)
                                .control_size(ControlSize::Large)
                                .disabled(s.logs.is_empty())
                                .on_press(move |_: &mut AppState, tx: &mut Tx| {
                                    tx.copy(&copy_text);
                                })
                                .build(k),
                        )
                        .child(
                            Button::new("Clear")
                                .icon(&theme::TRASH)
                                .variant(ButtonVariant::Outline)
                                .control_size(ControlSize::Large)
                                .disabled(s.logs.is_empty())
                                .on_press(|s: &mut AppState| s.logs.clear())
                                .build(k),
                        ),
                ),
        )
        .child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .radius(12.0)
                .fill(c.card_bg)
                .border(1.0, c.hairline)
                .child(log_body),
        )
}

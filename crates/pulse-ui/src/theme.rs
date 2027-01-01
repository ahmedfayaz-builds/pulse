//! Design tokens and uniform 16px stroke-1.5 icons for Pulse.

use rune::{Color, Icon, hex};
use rune_kit_core::{
    ButtonMetrics, BySize, IconButtonMetrics, Kit, PaletteSeed, SegmentedLook, SegmentedMetrics,
};

pub fn build_kit(dark: bool) -> Kit {
    let (bg, fg, accent, positive, warning, danger) = if dark {
        (
            hex("#111214").unwrap(),
            hex("#ededed").unwrap(),
            hex("#14b8a6").unwrap(),
            hex("#4cc38a").unwrap(),
            hex("#e5a93b").unwrap(),
            hex("#e5484d").unwrap(),
        )
    } else {
        (
            hex("#f7f7f8").unwrap(),
            hex("#171717").unwrap(),
            hex("#0d9488").unwrap(),
            hex("#16a34a").unwrap(),
            hex("#ca8a04").unwrap(),
            hex("#dc2626").unwrap(),
        )
    };

    let mut kit = Kit::from_palette(PaletteSeed { bg, fg, accent });
    kit.c.bg_base = if dark { hex("#18191c").unwrap() } else { hex("#ffffff").unwrap() };
    kit.c.bg_deep = if dark { hex("#0e0f11").unwrap() } else { hex("#f1f2f4").unwrap() };
    kit.c.layer_01 = if dark { hex("#18191c").unwrap() } else { hex("#ffffff").unwrap() };
    kit.c.layer_02 = if dark { hex("#202226").unwrap() } else { hex("#f1f2f4").unwrap() };
    kit.c.layer_03 = if dark { hex("#272a2f").unwrap() } else { hex("#e7e9ed").unwrap() };
    kit.c.layer_04 = if dark { hex("#2f3339").unwrap() } else { hex("#dcdfe5").unwrap() };
    kit.c.bg_contrast = fg;
    kit.c.text_contrast = bg;
    kit.c.bg_accent = accent;
    kit.c.text_accent = accent;
    kit.c.icon_accent = accent;
    kit.c.border_muted = fg.alpha(0.08);
    kit.c.border_base = fg.alpha(0.12);
    kit.c.border_strong = fg.alpha(0.18);
    kit.c.border_focus = accent;
    kit.c.success.fg = positive;
    kit.c.success.icon = positive;
    kit.c.warning.fg = warning;
    kit.c.warning.icon = warning;
    kit.c.danger.fg = danger;
    kit.c.danger.icon = danger;
    kit.c.info.fg = accent;
    kit.c.info.icon = accent;
    kit.radius.sm = 6.0;
    kit.radius.md = 8.0;
    kit.radius.lg = 12.0;

    let btn = |height, padding_x, radius, icon| ButtonMetrics {
        height,
        padding_x,
        radius,
        icon,
    };
    kit.metrics.button = Some(BySize {
        mini: btn(20.0, 8.0, 6.0, 12.0),
        small: btn(24.0, 8.0, 6.0, 12.0),
        regular: btn(28.0, 10.0, 6.0, 14.0),
        large: btn(32.0, 12.0, 8.0, 15.0),
        extra_large: btn(32.0, 14.0, 8.0, 15.0),
    });

    let ib = |size, radius, icon| IconButtonMetrics { size, radius, icon };
    kit.metrics.icon_button = Some(BySize {
        mini: ib(20.0, 6.0, 12.0),
        small: ib(24.0, 6.0, 13.0),
        regular: ib(28.0, 6.0, 14.0),
        large: ib(32.0, 8.0, 16.0),
        extra_large: ib(32.0, 8.0, 16.0),
    });

    kit.metrics.segmented = Some(SegmentedMetrics {
        height: 32.0,
        padding_x: 10.0,
        radius: 8.0,
        inset: 3.0,
        gap: 2.0,
    });

    let (track_fill, indicator_fill) = if dark {
        (hex("#141619").unwrap(), hex("#272a30").unwrap())
    } else {
        (hex("#e8eaee").unwrap(), hex("#ffffff").unwrap())
    };
    kit.metrics.segmented_look = Some(SegmentedLook {
        track_fill,
        track_border_width: 1.0,
        track_border_color: fg.alpha(0.08),
        indicator_fill,
        indicator_border_width: 1.0,
        indicator_border_color: fg.alpha(0.14),
        indicator_elevated: false,
        ..SegmentedLook::kit(&kit)
    });

    kit
}

/// Colors derived for direct `el()` / `Shape` drawing so every surface shares one neutral ramp.
#[derive(Clone, Copy)]
pub struct Colors {
    pub rail_bg: Color,
    pub page_bg: Color,
    pub card_bg: Color,
    pub raised_bg: Color,
    pub hairline: Color,
    pub hairline_strong: Color,
    pub text: Color,
    pub text_secondary: Color,
    pub text_muted: Color,
    pub accent: Color,
    pub positive: Color,
    pub warning: Color,
    pub danger: Color,
    pub track: Color,
    pub tick: Color,
    pub primary_fill: Color,
    pub primary_ink: Color,
    pub kofi: Color,
}

pub fn colors(dark: bool) -> Colors {
    if dark {
        let fg = hex("#ededed").unwrap();
        Colors {
            rail_bg: hex("#0e0f11").unwrap(),
            page_bg: hex("#111214").unwrap(),
            card_bg: hex("#18191c").unwrap(),
            raised_bg: hex("#232529").unwrap(),
            hairline: fg.alpha(0.08),
            hairline_strong: fg.alpha(0.14),
            text: fg,
            text_secondary: hex("#a1a1a6").unwrap(),
            text_muted: hex("#85858b").unwrap(),
            accent: hex("#14b8a6").unwrap(),
            positive: hex("#4cc38a").unwrap(),
            warning: hex("#e5a93b").unwrap(),
            danger: hex("#e5484d").unwrap(),
            track: fg.alpha(0.10),
            tick: fg.alpha(0.28),
            primary_fill: fg,
            primary_ink: hex("#111214").unwrap(),
            kofi: hex("#ff5e5b").unwrap(),
        }
    } else {
        let fg = hex("#171717").unwrap();
        Colors {
            rail_bg: hex("#f1f2f4").unwrap(),
            page_bg: hex("#f7f7f8").unwrap(),
            card_bg: hex("#ffffff").unwrap(),
            raised_bg: hex("#eceef1").unwrap(),
            hairline: fg.alpha(0.08),
            hairline_strong: fg.alpha(0.14),
            text: fg,
            text_secondary: hex("#525252").unwrap(),
            text_muted: hex("#6e6e73").unwrap(),
            accent: hex("#0d9488").unwrap(),
            positive: hex("#16a34a").unwrap(),
            warning: hex("#ca8a04").unwrap(),
            danger: hex("#dc2626").unwrap(),
            track: fg.alpha(0.10),
            tick: fg.alpha(0.26),
            primary_fill: fg,
            primary_ink: hex("#ffffff").unwrap(),
            kofi: hex("#e04845").unwrap(),
        }
    }
}

// Uniform 24x24 Lucide-style line icons rendered at 16px, stroke 1.5.
pub static PULSE: Icon = Icon {
    name: "pulse-mark",
    view: 24.0,
    body: r#"<path d="M2 12h4l3-8 5 16 4-8h4" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

pub static MONITOR: Icon = Icon {
    name: "pulse-monitor",
    view: 24.0,
    body: r#"<path d="M3 12h4l2.5-6 5 12L17 12h4" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

pub static SLIDERS: Icon = Icon {
    name: "pulse-sliders",
    view: 24.0,
    body: r#"<path d="M4 21v-7M4 10V3M12 21v-9M12 8V3M20 21v-5M20 12V3M1 14h6M9 8h6M17 16h6" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" fill="none"/>"#,
};

pub static HISTORY: Icon = Icon {
    name: "pulse-history",
    view: 24.0,
    body: r#"<path d="M3 12a9 9 0 1 0 3-6.7L3 8M3 3v5h5M12 7v5l3 2" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

pub static TERMINAL: Icon = Icon {
    name: "pulse-terminal",
    view: 24.0,
    body: r#"<path d="M4 17l6-6-6-6M12 19h8" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

pub static BOLT: Icon = Icon {
    name: "pulse-bolt",
    view: 24.0,
    body: r#"<path d="M13 2L3 14h9l-1 8 10-12h-9l1-8z" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round" fill="none"/>"#,
};

pub static WAVE: Icon = Icon {
    name: "pulse-wave",
    view: 24.0,
    body: r#"<path d="M2 12c2-4 4-4 6 0s4 4 6 0 4-4 6 0" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" fill="none"/>"#,
};

pub static WIFI: Icon = Icon {
    name: "pulse-wifi",
    view: 24.0,
    body: r#"<path d="M5 12.6a10 10 0 0 1 14 0M8.5 16.1a5 5 0 0 1 7 0M1.5 9a15 15 0 0 1 21 0M12 20h.01" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" fill="none"/>"#,
};

pub static DOWNLOAD: Icon = Icon {
    name: "pulse-download",
    view: 24.0,
    body: r#"<path d="M12 3v12M7 10l5 5 5-5M4 20h16" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

pub static PLAY: Icon = Icon {
    name: "pulse-play",
    view: 24.0,
    body: r#"<path d="M7 5l12 7-12 7V5z" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round" fill="none"/>"#,
};

pub static STOP: Icon = Icon {
    name: "pulse-stop",
    view: 24.0,
    body: r#"<rect x="6" y="6" width="12" height="12" rx="2" stroke="currentColor" stroke-width="1.5" fill="none"/>"#,
};

pub static SUN: Icon = Icon {
    name: "pulse-sun",
    view: 24.0,
    body: r#"<circle cx="12" cy="12" r="4" stroke="currentColor" stroke-width="1.5" fill="none"/><path d="M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" fill="none"/>"#,
};

pub static MOON: Icon = Icon {
    name: "pulse-moon",
    view: 24.0,
    body: r#"<path d="M21 12.8A9 9 0 1 1 11.2 3 7 7 0 0 0 21 12.8z" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round" fill="none"/>"#,
};

pub static COPY: Icon = Icon {
    name: "pulse-copy",
    view: 24.0,
    body: r#"<rect x="9" y="9" width="11" height="11" rx="2" stroke="currentColor" stroke-width="1.5" fill="none"/><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" fill="none"/>"#,
};

pub static TRASH: Icon = Icon {
    name: "pulse-trash",
    view: 24.0,
    body: r#"<path d="M4 7h16M10 11v6M14 11v6M6 7l1 13h10l1-13M9 7V4h6v3" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

pub static GAUGE: Icon = Icon {
    name: "pulse-gauge",
    view: 24.0,
    body: r#"<path d="M12 14l4-4M4.9 19.1A10 10 0 1 1 19.1 19.1" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" fill="none"/>"#,
};

pub static CHART: Icon = Icon {
    name: "pulse-chart",
    view: 24.0,
    body: r#"<path d="M3 19h18M4 15l5-5 4 4 7-7" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

pub static EYE: Icon = Icon {
    name: "pulse-eye",
    view: 24.0,
    body: r#"<path d="M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7-10-7-10-7z" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round" fill="none"/><circle cx="12" cy="12" r="3" stroke="currentColor" stroke-width="1.5" fill="none"/>"#,
};

pub static EYE_OFF: Icon = Icon {
    name: "pulse-eye-off",
    view: 24.0,
    body: r#"<path d="M9.9 4.2A9.8 9.8 0 0 1 12 4c6.5 0 10 8 10 8a18.5 18.5 0 0 1-2.2 3.2M6.6 6.6A18.3 18.3 0 0 0 2 12s3.5 8 10 8a9.8 9.8 0 0 0 5.4-1.6M14.1 14.1a3 3 0 1 1-4.2-4.2M3 3l18 18" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

pub static SHIELD_CHECK: Icon = Icon {
    name: "pulse-shield-check",
    view: 24.0,
    body: r#"<path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round" fill="none"/><path d="M9 12l2 2 4-4" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

pub static REFRESH: Icon = Icon {
    name: "pulse-refresh",
    view: 24.0,
    body: r#"<path d="M21 12a9 9 0 1 1-2.64-6.36L21 8M21 3v5h-5" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

pub static KOFI: Icon = Icon {
    name: "pulse-kofi",
    view: 24.0,
    body: r#"<path d="M17 8h1a4 4 0 1 1 0 8h-1M3 8h14v9a4 4 0 0 1-4 4H7a4 4 0 0 1-4-4Z" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" fill="none"/><path d="M10 12.2c-.8-.9-2.2-.8-2.8.2-.5.9-.2 2 .6 2.6L10 16.8l2.2-1.8c.8-.6 1.1-1.7.6-2.6-.6-1-2-1.1-2.8-.2Z" fill="currentColor" stroke="none"/>"#,
};

pub static EXTERNAL_LINK: Icon = Icon {
    name: "pulse-external-link",
    view: 24.0,
    body: r#"<path d="M15 3h6v6M10 14L21 3M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

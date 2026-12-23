# Architecture

Pulse is organized into three crates:

```text
crates/
├── pulse-core/          # Engines, server catalog, diagnostics, health, history, export
│   └── src/
│       ├── config.rs    # iPerf3 TestConfig, Preset, validation, CLI arg builder
│       ├── engine.rs    # Pure-Rust iperf3 wire-protocol client & server
│       ├── internet.rs  # Adaptive multi-stream HTTP test, ICMP loss, loaded latency, interface/VPN meta
│       ├── servers.rs   # Built-in Cloudflare/Hetzner/OVH catalog + cached LibreSpeed discovery
│       ├── doctor.rs    # Runtime, TLS, interface, DNS, endpoint, history & iperf3 checks
│       ├── runner.rs    # Optional external iperf3 subprocess runner
│       ├── parser.rs    # NDJSON (--json-stream) + console regex fallback
│       ├── health.rs    # HealthStatus thresholds & verdict builder
│       ├── report.rs    # CSV, plain-text, and PDF 1.4 vector report generator
│       └── history.rs   # Persistent hosts, server, theme, privacy, and run history
├── pulse-cli/           # Standalone CLI frontend (clap + serde_json + tokio)
│   └── src/main.rs      # pretty/simple/csv/json output, --doctor, --list-servers, --history
└── pulse-ui/            # Native GPU-rendered Rune desktop frontend (rune + rune-kit-core)
    ├── build.rs         # Embeds Windows .ico via winresource
    ├── assets/          # pulse.png (window icon) & pulse.ico (Win32 exe icon)
    └── src/
        ├── main.rs      # AppSpec, keyboard shortcuts, scenes, headless UI tests
        ├── state.rs     # AppState, Internet & iPerf3 Tokio bridges, history, rfd exports
        ├── theme.rs     # Neutral graphite/paper tokens, Signal Teal accent, icons
        └── views.rs     # Top bar, rail, Monitor/Parameters/History/Diagnostics/Console views
```

## Internet Speed Test Engine (`pulse-core::internet`)

`run_internet_test` runs blocking HTTP and ICMP work inside `tokio::task::spawn_blocking` and streams `InternetEvent` updates to the caller:

1. **Metadata & Interface Detection:** Detects local LAN IP, physical interface (`Ethernet`/`Wi-Fi`), and active VPN tunnels (`utun`, `wg`, `tailscale`, `WireGuard`, etc.), then fetches ISP/ASN/edge metadata from `speed.cloudflare.com/meta` (fallback: `ipinfo.io/json`). On Windows, subprocesses use `CREATE_NO_WINDOW` (`0x0800_0000`) to prevent console flashes.
2. **Latency & Packet Loss:** Sends 1 warmup + 10 HTTP probes to compute median/min/max RTT and jitter, followed by 10 OS `ping` ICMP probes for wire-level packet loss (falls back to HTTP probe loss if ICMP is blocked).
3. **Adaptive Download & Upload:** Opens 2 parallel HTTP streams (`ureq` with `rustls` + `webpki-roots`), scaling up to 4/6/8 streams at 0.6s based on observed throughput. Excludes the first 1.2s slow-start ramp and computes a 10% trimmed mean steady-state Mbps while a background `LoadedLatencyProbe` measures bufferbloat (`A+`–`F`).
4. **WAF Fallback:** If Cloudflare returns HTTP 403, the engine automatically switches to Hetzner Nuremberg (`nbg1-speed.hetzner.com`) and `postman-echo.com`.

## Pure-Rust `iperf3` Wire Engine (`pulse-core::engine`)

`run_native` implements the `iperf3` TCP control channel and parallel data streams using `tokio::net`:

1. **Handshake:** Client connects to `host:port` over TCP and sends a 37-byte ASCII session cookie.
2. **Parameter Exchange (`PARAM_EXCHANGE = 9`):** Server requests parameters; client sends a 4-byte big-endian length-prefixed JSON payload.
3. **Stream Setup (`CREATE_STREAMS = 10`):** Client opens `parallel` TCP or UDP data sockets.
4. **Execution (`TEST_START = 1`, `TEST_RUNNING = 2`):** Workers stream `IperfEvent::Interval` telemetry over an `mpsc` channel.
5. **Teardown (`TEST_END = 4`, `EXCHANGE_RESULTS = 13`, `IPERF_DONE = 16`):** Exchanges final JSON `WireResults` and emits `IperfEvent::End`.

## UI Threading Model

- `tokio::runtime::Runtime` runs all network I/O, catalog refreshes, diagnostics, and timers off the UI thread.
- View callbacks hold a `CancellationToken` for clean abort across both Internet and `iperf3` modes.
- Telemetry updates, diagnostics results, and `rfd` export statuses marshal back to the Rune UI thread via `AppHandle::update`.

# Pulse

Standalone desktop and CLI network speed tester written in Rust and Rune.

Pulse supports both one-click **Internet speed tests** (Cloudflare Anycast, Hetzner/OVH mirrors, and cached LibreSpeed servers with bufferbloat and ICMP packet loss) and **LAN / peer-to-peer `iperf3` testing** over the native wire protocol—no Java, Electron, or external `iperf3` binary required.

## Features

- **Internet speed test mode:** Adaptive multi-stream download and upload (2–8 streams, steady-state trimmed mean), idle median/min/max latency, jitter, wire-level ICMP packet loss (with HTTP fallback), loaded latency / **bufferbloat grade** (`A+`–`F`), and automatic Cloudflare HTTP 403 fallback to Hetzner Nuremberg.
- **Server catalog & presets:** Cloudflare Anycast by default, built-in Hetzner/OVH nodes, and cached LibreSpeed server discovery (`servers.json`). Quick (`4s`), Standard (`8s`), and Extended (`12s`) presets with configurable safety transfer caps.
- **Pure-Rust `iperf3` engine:** Client and Server modes implementing the `iperf3` control handshake and parallel TCP/UDP streams (`pulse-core::engine::run_native`), plus optional external `iperf3` binary override.
- **Privacy Mode:** Redact ISP, ASN, location, public IP, LAN IP, edge node, and VPN name across the UI, exports, and CLI (`Ctrl/Cmd+P` or `--privacy`).
- **Diagnostics (`--doctor`):** Checks runtime, bundled TLS (`rustls`), active interface/VPN, DNS, endpoint reachability, history storage, and external `iperf3` availability.
- **Standalone CLI (`pulse-cli`):** Scriptable speed tests with `--simple`, `--csv`, `--json`, `--server`, `--country`, `--list-servers`, `--expect-edge`, `--privacy`, `--history`, and `--doctor --offline`.
- **Meter & Graph views:** Switch between a calibrated 240° logarithmic dial and an interactive line chart with hover scrubbing (download and upload series in Internet mode).
- **Session exports & history:** Export completed runs as **PDF** (with embedded vector throughput graph), **CSV**, or **TXT**. Persists recent hosts, selected server, theme, privacy setting, and past runs locally.

## Quick Start

1. Download `pulse-*` (desktop) or `pulse-cli-*` (CLI) from [Releases](https://github.com/ahmedfayaz-builds/pulse/releases/latest).
2. **Internet test:** Open Pulse in **Internet** mode (default), pick a server, choose a preset, and press **Start test**.
3. **LAN / `iperf3` test:** Run one machine in **Server** mode and press **Start listener** (port `5201`), then run a second machine in **Client** mode targeting that IP.

### CLI Examples

```bash
pulse-cli
pulse-cli --preset quick --json --privacy
pulse-cli --csv --no-save --expect-edge SIN
pulse-cli --list-servers --country DE
pulse-cli --doctor --offline --json
```

## Building from Source

Requires Rust (recent stable). On Linux, install the graphics/windowing development libraries used by Rune:

```bash
sudo apt-get install -y --no-install-recommends mesa-vulkan-drivers libvulkan1 libxkbcommon-dev libwayland-dev pkg-config libgtk-3-dev
```

Build and test:

```bash
cargo test --workspace
cargo build --release -p pulse-ui -p pulse-cli
```

Release binaries are written to `target/release/pulse-ui` and `target/release/pulse-cli` (`.exe` on Windows).

## Documentation

- [Architecture](docs/architecture.md) — Workspace layout, Internet and `iperf3` engines, diagnostics, CLI, and Rune UI bridge.
- [Code signing](docs/code-signing.md) — How Windows releases are signed, and the code signing policy.
- [Protocol & Metrics](docs/protocol-and-metrics.md) — TCP vs UDP metrics, health thresholds, export formats, and local history storage.

## Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org). Team roles and the privacy policy are in [docs/code-signing.md](docs/code-signing.md#code-signing-policy).

## License

[MIT](LICENSE)

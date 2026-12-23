//! Environment and connectivity diagnostics (`pulse-cli --doctor` and UI Diagnostics tab).

use std::net::ToSocketAddrs;
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::history::AppHistory;
use crate::internet::detect_local_interface;
use crate::runner::resolve_iperf3_binary;
use crate::servers::USER_AGENT;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DoctorStatus {
    Ok,
    Warn,
    Fail,
    Skip,
}

impl DoctorStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Ok => "Ok",
            Self::Warn => "Warn",
            Self::Fail => "Fail",
            Self::Skip => "Skip",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct DoctorCheck {
    pub name: String,
    pub status: DoctorStatus,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DoctorReport {
    pub ok: bool,
    pub checks: Vec<DoctorCheck>,
}

impl DoctorReport {
    pub fn to_text(&self) -> String {
        self.checks
            .iter()
            .map(|c| format!("[{:<4}] {:<16} {}", c.status.label(), c.name, c.detail))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

pub fn run_diagnostics(offline: bool) -> DoctorReport {
    let mut checks = Vec::new();
    let version = env!("CARGO_PKG_VERSION");

    checks.push(DoctorCheck {
        name: "Runtime".into(),
        status: DoctorStatus::Ok,
        detail: format!("Pulse {version} · {} {}", std::env::consts::OS, std::env::consts::ARCH),
    });

    checks.push(DoctorCheck {
        name: "TLS".into(),
        status: DoctorStatus::Ok,
        detail: "rustls + webpki-roots bundled".into(),
    });

    let (iface, _ty, vpn, lan_ip) = detect_local_interface();
    let iface_detail = if vpn.is_empty() {
        format!("{iface} · LAN {lan_ip}")
    } else {
        format!("{iface} · LAN {lan_ip} · VPN {vpn}")
    };
    checks.push(DoctorCheck {
        name: "Interface".into(),
        status: DoctorStatus::Ok,
        detail: iface_detail,
    });

    if offline {
        checks.push(DoctorCheck {
            name: "DNS".into(),
            status: DoctorStatus::Skip,
            detail: "Skipped (--offline)".into(),
        });
        checks.push(DoctorCheck {
            name: "Endpoint".into(),
            status: DoctorStatus::Skip,
            detail: "Skipped (--offline)".into(),
        });
    } else {
        checks.push(check_dns("speed.cloudflare.com"));
        checks.push(check_endpoint());
    }

    checks.push(check_history());

    let iperf = resolve_iperf3_binary(None);
    checks.push(DoctorCheck {
        name: "External iperf3".into(),
        status: DoctorStatus::Ok,
        detail: match iperf {
            Some(p) => format!("Found at {}", p.display()),
            None => "Not installed (built-in Rust engine active)".into(),
        },
    });

    let ok = !checks.iter().any(|c| c.status == DoctorStatus::Fail);
    DoctorReport { ok, checks }
}

fn check_dns(host: &str) -> DoctorCheck {
    let t0 = Instant::now();
    match format!("{host}:443").to_socket_addrs() {
        Ok(mut addrs) => {
            let ms = t0.elapsed().as_secs_f64() * 1000.0;
            if let Some(addr) = addrs.next() {
                DoctorCheck {
                    name: "DNS".into(),
                    status: DoctorStatus::Ok,
                    detail: format!("{host} -> {} ({ms:.0} ms)", addr.ip()),
                }
            } else {
                DoctorCheck {
                    name: "DNS".into(),
                    status: DoctorStatus::Fail,
                    detail: format!("{host}: no addresses resolved"),
                }
            }
        }
        Err(e) => DoctorCheck {
            name: "DNS".into(),
            status: DoctorStatus::Fail,
            detail: format!("{host}: {e}"),
        },
    }
}

fn check_endpoint() -> DoctorCheck {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(5))
        .user_agent(USER_AGENT)
        .build();
    let t0 = Instant::now();
    match agent
        .get("https://speed.cloudflare.com/__down?bytes=0")
        .set("Accept", "*/*")
        .set("Origin", "https://speed.cloudflare.com")
        .set("Referer", "https://speed.cloudflare.com/")
        .call()
    {
        Ok(resp) => {
            let ms = t0.elapsed().as_secs_f64() * 1000.0;
            let status = resp.status();
            let _ = std::io::copy(&mut resp.into_reader(), &mut std::io::sink());
            DoctorCheck {
                name: "Endpoint".into(),
                status: DoctorStatus::Ok,
                detail: format!("speed.cloudflare.com HTTP {status} ({ms:.0} ms)"),
            }
        }
        Err(ureq::Error::Status(403, _)) => DoctorCheck {
            name: "Endpoint".into(),
            status: DoctorStatus::Warn,
            detail: "speed.cloudflare.com HTTP 403 (Hetzner fallback active)".into(),
        },
        Err(ureq::Error::Status(code, _)) => DoctorCheck {
            name: "Endpoint".into(),
            status: DoctorStatus::Warn,
            detail: format!("speed.cloudflare.com HTTP {code}"),
        },
        Err(e) => DoctorCheck {
            name: "Endpoint".into(),
            status: DoctorStatus::Fail,
            detail: format!("speed.cloudflare.com: {e}"),
        },
    }
}

fn check_history() -> DoctorCheck {
    let path = AppHistory::storage_path();
    let count = if path.exists() {
        AppHistory::load().runs.len()
    } else {
        0
    };
    DoctorCheck {
        name: "History".into(),
        status: DoctorStatus::Ok,
        detail: format!("{} ({count} runs)", path.display()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_diagnostics_skips_network_and_passes() {
        let rep = run_diagnostics(true);
        assert!(rep.ok);
        let dns = rep.checks.iter().find(|c| c.name == "DNS").unwrap();
        let ep = rep.checks.iter().find(|c| c.name == "Endpoint").unwrap();
        assert_eq!(dns.status, DoctorStatus::Skip);
        assert_eq!(ep.status, DoctorStatus::Skip);
    }
}

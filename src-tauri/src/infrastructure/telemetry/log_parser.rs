use std::sync::OnceLock;

use regex::Regex;

use crate::domain::telemetry::{ChunkyProgress, ClientPlatform, LogLevel};

#[derive(Debug, Clone, PartialEq)]
pub enum ParsedLogSignal {
    ServerReady,
    SaveCompleted,
    PlayerJoined {
        username: String,
        platform: ClientPlatform,
    },
    PlayerLeft {
        username: String,
    },
    TpsSample {
        tps_1m: f64,
        mspt: Option<f64>,
    },
    ChunkyUpdate(ChunkyProgress),
    ChunkyDone {
        world: String,
    },
    NetherNetEndpoint {
        host: String,
        port: u16,
    },
    NetherNetCheckWarning {
        region: String,
        port: Option<u16>,
    },
    NetherNetCheckVerified {
        protocol: String,
    },
    FatalCrash(String),
}

fn nethernet_endpoint_regex() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"Registered with the external signaling service\.\s*Players can join at\s+(https?://)?([A-Za-z0-9._\-]+)(?::([0-9]{1,5}))?",
        )
        .ok()
    })
    .as_ref()
}

fn nethernet_check_warning_regex() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"NXS:\s*IPv[46]\s+(?:assisted|direct)\s+connection check from\s+([A-Za-z0-9._\-]+)\s+failed(?:.*Check UDP port\s+([0-9]{1,5}))?",
        )
        .ok()
    })
    .as_ref()
}

fn nethernet_check_success_regex() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"NXS:\s*(IPv[46])\s+is available for player connections").ok()
    })
    .as_ref()
}

fn ansi_regex() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\x1B\[[0-9;?]*[ -/]*[@-~]").ok())
        .as_ref()
}

fn join_regex() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r": ([A-Za-z0-9_.\-]{2,32}) joined the game").ok())
        .as_ref()
}

fn leave_regex() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r": ([A-Za-z0-9_.\-]{2,32}) left the game").ok())
        .as_ref()
}

fn tps_regex() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"TPS from last (?:5s, )?1m, 5m, 15m:\s*\*?([0-9]+(?:\.[0-9]+)?)").ok()
    })
    .as_ref()
}

fn mspt_regex() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"([0-9]+(?:\.[0-9]+)?)\s*mspt").ok())
        .as_ref()
}

fn chunky_progress_regex() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"\[Chunky\] Task running for ([A-Za-z0-9_\-]+)\.\s*Processed:\s*([0-9]+)\s*chunks\s*\(([0-9]+(?:\.[0-9]+)?)%\),\s*ETA:\s*([0-9:]+),\s*Rate:\s*([0-9]+(?:\.[0-9]+)?)\s*cps",
        )
        .ok()
    })
    .as_ref()
}

fn chunky_done_regex() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\[Chunky\] Task finished for ([A-Za-z0-9_\-]+)").ok())
        .as_ref()
}

/// Strips ANSI escape codes for clean search, filtering, and parsing.
pub fn strip_ansi(input: &str) -> String {
    if let Some(re) = ansi_regex() {
        re.replace_all(input, "").into_owned()
    } else {
        input.to_string()
    }
}

/// Infers structured log level from a Minecraft/Paper/Fabric console line.
pub fn detect_log_level(clean_line: &str) -> LogLevel {
    if clean_line.contains("/ERROR]")
        || clean_line.contains("[ERROR]")
        || clean_line.contains("FATAL]")
        || clean_line.contains("Exception")
    {
        LogLevel::Error
    } else if clean_line.contains("/WARN]") || clean_line.contains("[WARN]") {
        LogLevel::Warn
    } else if clean_line.contains("/DEBUG]") || clean_line.contains("[DEBUG]") {
        LogLevel::Debug
    } else {
        LogLevel::Info
    }
}

/// Parses operational signals from a single stripped server stdout/stderr line.
pub fn parse_log_signal(
    clean_line: &str,
    floodgate_prefix: &str,
    active_chunky_radius: u32,
) -> Option<ParsedLogSignal> {
    if clean_line.contains("Done (") && clean_line.contains("For help, type \"help\"") {
        return Some(ParsedLogSignal::ServerReady);
    }

    if clean_line.contains("Saved the game") || clean_line.contains("Saved the world") {
        return Some(ParsedLogSignal::SaveCompleted);
    }

    if let Some(re) = join_regex() {
        if let Some(caps) = re.captures(clean_line) {
            if let Some(name) = caps.get(1).map(|m| m.as_str().to_string()) {
                let platform = if !floodgate_prefix.is_empty() && name.starts_with(floodgate_prefix)
                {
                    ClientPlatform::Bedrock
                } else {
                    ClientPlatform::JavaOrCustom
                };
                return Some(ParsedLogSignal::PlayerJoined {
                    username: name,
                    platform,
                });
            }
        }
    }

    if let Some(re) = leave_regex() {
        if let Some(caps) = re.captures(clean_line) {
            if let Some(name) = caps.get(1).map(|m| m.as_str().to_string()) {
                return Some(ParsedLogSignal::PlayerLeft { username: name });
            }
        }
    }

    if let Some(re) = tps_regex() {
        if let Some(caps) = re.captures(clean_line) {
            if let Some(tps_val) = caps.get(1).and_then(|m| m.as_str().parse::<f64>().ok()) {
                let mspt = mspt_regex()
                    .and_then(|mre| mre.captures(clean_line))
                    .and_then(|c| c.get(1))
                    .and_then(|m| m.as_str().parse::<f64>().ok());
                return Some(ParsedLogSignal::TpsSample {
                    tps_1m: tps_val.min(20.0),
                    mspt,
                });
            }
        }
    }

    if let Some(re) = chunky_progress_regex() {
        if let Some(caps) = re.captures(clean_line) {
            let world = caps
                .get(1)
                .map(|m| m.as_str().to_string())
                .unwrap_or_else(|| "world".to_string());
            let chunks = caps
                .get(2)
                .and_then(|m| m.as_str().parse::<u64>().ok())
                .unwrap_or(0);
            let pct = caps
                .get(3)
                .and_then(|m| m.as_str().parse::<f32>().ok())
                .unwrap_or(0.0);
            let eta = caps
                .get(4)
                .map(|m| m.as_str().to_string())
                .unwrap_or_else(|| "00:00:00".to_string());
            let rate = caps
                .get(5)
                .and_then(|m| m.as_str().parse::<f32>().ok())
                .unwrap_or(0.0);
            return Some(ParsedLogSignal::ChunkyUpdate(ChunkyProgress {
                world,
                radius: active_chunky_radius,
                progress_pct: pct,
                chunks_processed: chunks,
                rate_cps: rate,
                eta,
                running: true,
            }));
        }
    }

    if let Some(re) = chunky_done_regex() {
        if let Some(caps) = re.captures(clean_line) {
            let world = caps
                .get(1)
                .map(|m| m.as_str().to_string())
                .unwrap_or_else(|| "world".to_string());
            return Some(ParsedLogSignal::ChunkyDone { world });
        }
    }

    if let Some(re) = nethernet_endpoint_regex() {
        if let Some(caps) = re.captures(clean_line) {
            if let Some(host) = caps.get(2).map(|m| m.as_str().trim_end_matches('.').to_string()) {
                let scheme = caps.get(1).map(|m| m.as_str()).unwrap_or("");
                let default_port = if scheme.eq_ignore_ascii_case("http://") {
                    80
                } else {
                    443
                };
                let port = caps
                    .get(3)
                    .and_then(|m| m.as_str().parse::<u16>().ok())
                    .unwrap_or(default_port);
                return Some(ParsedLogSignal::NetherNetEndpoint { host, port });
            }
        }
    }

    if let Some(re) = nethernet_check_warning_regex() {
        if let Some(caps) = re.captures(clean_line) {
            let region = caps
                .get(1)
                .map(|m| m.as_str().to_string())
                .unwrap_or_else(|| "remote".to_string());
            let port = caps
                .get(2)
                .and_then(|m| m.as_str().parse::<u16>().ok());
            return Some(ParsedLogSignal::NetherNetCheckWarning { region, port });
        }
    }

    if let Some(re) = nethernet_check_success_regex() {
        if let Some(caps) = re.captures(clean_line) {
            let protocol = caps
                .get(1)
                .map(|m| m.as_str().to_string())
                .unwrap_or_else(|| "IPv4".to_string());
            return Some(ParsedLogSignal::NetherNetCheckVerified { protocol });
        }
    }

    if clean_line.contains("OutOfMemoryError")
        || clean_line.contains("A fatal error has been detected by the Java Runtime Environment")
        || clean_line.contains("The server has stopped responding!")
        || clean_line.contains("requires running the server with Java")
        || clean_line.contains("UnsupportedClassVersionError")
        || clean_line.contains("Unrecognized VM option")
        || clean_line.contains("FAILED TO BIND TO PORT")
        || clean_line.contains("Perhaps a server is already running on that port")
        || clean_line.contains("Failed to load datapacks, can't proceed with server load")
        || clean_line.contains("Registry loading errors:")
    {
        return Some(ParsedLogSignal::FatalCrash(clean_line.to_string()));
    }

    None
}

/// Returns true if the fatal error is a deterministic configuration/environment error
/// where blindly repeating identical restarts in the watchdog will always fail.
pub fn is_deterministic_startup_error(reason: &str) -> bool {
    reason.contains("requires running the server with Java")
        || reason.contains("UnsupportedClassVersionError")
        || reason.contains("Unrecognized VM option")
        || reason.contains("FAILED TO BIND TO PORT")
        || reason.contains("Perhaps a server is already running on that port")
        || reason.contains("Failed to load datapacks, can't proceed with server load")
        || reason.contains("Registry loading errors:")
}

/// Extracts the required Java major version from a server startup error message
/// such as `"Minecraft 26.1 and newer requires running the server with Java 25 or above"`.
pub fn extract_required_java_from_log(reason: &str) -> Option<u32> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    let re = RE
        .get_or_init(|| Regex::new(r"with Java\s+([0-9]{1,2})\s+or above").ok())
        .as_ref()?;
    re.captures(reason)
        .and_then(|c| c.get(1))
        .and_then(|m| m.as_str().parse::<u32>().ok())
}


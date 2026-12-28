use crate::domain::error::DomainResult;
use crate::domain::security::validate_jvm_arg;
use crate::domain::server::{JvmPreset, PerformanceConfig};

/// Generates optimized JVM arguments tailored to selected GC preset, Java major version, and host RAM bounds.
pub fn build_jvm_flags(
    perf: &PerformanceConfig,
    java_major_version: u32,
    safe_max_ram_mb: u32,
) -> DomainResult<Vec<String>> {
    let clamped_max = perf.max_ram_mb.min(safe_max_ram_mb.max(1024)).max(512);
    let clamped_min = perf.min_ram_mb.min(clamped_max).max(512);

    let mut args = vec![
        format!("-Xms{}M", clamped_min),
        format!("-Xmx{}M", clamped_max),
        "-Dfile.encoding=UTF-8".to_string(),
        "-Dterminal.jline=false".to_string(),
        "-Dterminal.ansi=true".to_string(),
        "-Dpaper.playerconnection.keepalive=60".to_string(),
        "-Djava.net.preferIPv4Stack=false".to_string(),
    ];

    match perf.jvm_preset {
        JvmPreset::LowLatencyZgc => {
            // Keep physical RAM lean when hosting + playing on the same laptop:
            // SoftMaxHeapSize (~75% of Xmx) + ZUncommit prevents ZGC from hoarding RAM and
            // triggering catastrophic Linux/Windows swap pauses (2,000–15,000ms freezes).
            let soft_max_mb = ((clamped_max * 3) / 4).max(clamped_min).min(clamped_max);
            if java_major_version >= 24 {
                // JDK 24/25+ (JEP 490): Generational ZGC is the only ZGC mode;
                // passing -XX:+ZGenerational is deprecated/removed.
                args.extend([
                    "-XX:+UseZGC".to_string(),
                    format!("-XX:SoftMaxHeapSize={soft_max_mb}M"),
                    "-XX:+ZUncommit".to_string(),
                    "-XX:ZUncommitDelay=30".to_string(),
                    "-XX:+DisableExplicitGC".to_string(),
                    "-XX:+PerfDisableSharedMem".to_string(),
                ]);
            } else if java_major_version >= 21 {
                args.extend([
                    "-XX:+UseZGC".to_string(),
                    "-XX:+ZGenerational".to_string(),
                    format!("-XX:SoftMaxHeapSize={soft_max_mb}M"),
                    "-XX:+ZUncommit".to_string(),
                    "-XX:ZUncommitDelay=30".to_string(),
                    "-XX:+DisableExplicitGC".to_string(),
                    "-XX:+PerfDisableSharedMem".to_string(),
                ]);
            } else {
                // Safe fallback to Aikar's G1GC if user pinned Java 17
                args.extend(aikars_flags(clamped_max));
            }
        }
        JvmPreset::BalancedAikars => {
            args.extend(aikars_flags(clamped_max));
        }
        JvmPreset::LowRamLaptop => {
            args.extend([
                "-XX:+UseG1GC".to_string(),
                "-XX:+ParallelRefProcEnabled".to_string(),
                "-XX:MaxGCPauseMillis=150".to_string(),
                "-XX:+UnlockExperimentalVMOptions".to_string(),
                "-XX:+DisableExplicitGC".to_string(),
                "-XX:G1NewSizePercent=20".to_string(),
                "-XX:G1MaxNewSizePercent=35".to_string(),
                "-XX:G1HeapRegionSize=4M".to_string(),
                "-XX:G1ReservePercent=15".to_string(),
                "-XX:InitiatingHeapOccupancyPercent=20".to_string(),
            ]);
        }
    }

    for custom in &perf.custom_jvm_args {
        args.push(validate_jvm_arg(custom)?);
    }

    Ok(args)
}

fn aikars_flags(max_ram_mb: u32) -> Vec<String> {
    let high_mem = max_ram_mb >= 12288;
    vec![
        "-XX:+UseG1GC".to_string(),
        "-XX:+ParallelRefProcEnabled".to_string(),
        "-XX:MaxGCPauseMillis=200".to_string(),
        "-XX:+UnlockExperimentalVMOptions".to_string(),
        "-XX:+DisableExplicitGC".to_string(),
        "-XX:+AlwaysPreTouch".to_string(),
        format!("-XX:G1NewSizePercent={}", if high_mem { 40 } else { 30 }),
        format!("-XX:G1MaxNewSizePercent={}", if high_mem { 50 } else { 40 }),
        format!("-XX:G1HeapRegionSize={}M", if high_mem { 16 } else { 8 }),
        format!("-XX:G1ReservePercent={}", if high_mem { 15 } else { 20 }),
        "-XX:G1HeapWastePercent=5".to_string(),
        "-XX:G1MixedGCCountTarget=4".to_string(),
        format!(
            "-XX:InitiatingHeapOccupancyPercent={}",
            if high_mem { 20 } else { 15 }
        ),
        "-XX:G1MixedGCLiveThresholdPercent=90".to_string(),
        "-XX:G1RSetUpdatingPauseTimePercent=5".to_string(),
        "-XX:SurvivorRatio=32".to_string(),
        "-XX:+PerfDisableSharedMem".to_string(),
        "-XX:MaxTenuringThreshold=1".to_string(),
    ]
}

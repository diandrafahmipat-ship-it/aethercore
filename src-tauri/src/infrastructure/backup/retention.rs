use crate::domain::backup::BackupRecord;

/// Determines which backup records should be pruned to enforce BOTH `max_count`
/// and `max_total_bytes` retention policies, always preserving at least the single newest backup.
pub fn select_backups_to_prune(
    backups_desc: &[BackupRecord],
    max_count: u32,
    max_total_bytes: u64,
) -> Vec<BackupRecord> {
    if backups_desc.len() <= 1 {
        return Vec::new();
    }

    // Sort newest first defensively in case caller passed unsorted slice
    let mut sorted = backups_desc.to_vec();
    sorted.sort_by_key(|a| std::cmp::Reverse(a.created_at));

    let effective_max_count = max_count.max(1) as usize;
    let mut kept_bytes: u64 = 0;
    let mut to_prune = Vec::new();

    for (idx, record) in sorted.into_iter().enumerate() {
        if idx == 0 {
            // Always keep the newest backup
            kept_bytes = kept_bytes.saturating_add(record.size_bytes);
            continue;
        }
        let exceeds_count = idx >= effective_max_count;
        let exceeds_size =
            max_total_bytes > 0 && kept_bytes.saturating_add(record.size_bytes) > max_total_bytes;

        if exceeds_count || exceeds_size {
            to_prune.push(record);
        } else {
            kept_bytes = kept_bytes.saturating_add(record.size_bytes);
        }
    }

    to_prune
}

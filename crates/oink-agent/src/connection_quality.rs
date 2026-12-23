use std::sync::OnceLock;
use std::time::Instant;

pub(crate) fn now_ms_at(now: Instant) -> u64 {
    static ORIGIN: OnceLock<Instant> = OnceLock::new();
    now.saturating_duration_since(*ORIGIN.get_or_init(|| now)).as_secs() * 1000
}

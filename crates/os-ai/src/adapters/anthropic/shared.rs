//! Wiederexport von [`crate::adapters::shared`]: Die gemeinsamen Adapter-Bausteine lagen bis M4-N01 (Auflage B5) hier;
//! der alte Pfad bleibt für bestehende Aufrufer gültig.
pub use crate::adapters::shared::{
    base64_encode, image_input, sniff_image_media_type, AdapterReply, ApiKey, OutputLimitReached,
    QuotaLatch, QuotaStop, ReportedCost,
};
pub(crate) use crate::adapters::shared::{
    elapsed_ms, error_message, http_failure, opt_u64, quota_failure, rate_limited, raw_from_text,
    redact_attempt, redact_failure, retry_after, wall_millis,
};

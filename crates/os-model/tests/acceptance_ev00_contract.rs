// acceptance: independent
//! Unabhängige Abnahmetests zu den Vertragstypen (EV-00), nur aus `docs/spec/12-evnxt.md` (CLOUD-001, -003, -012,
//! -013, Abschnitt F).
use os_model::evnxt::{
    part_count, part_range, AccountInfo, ErrorCode, FailReason, UploadState, Website,
    SCOPE_CRAWL_WRITE, UPLOAD_ENCODING, UPLOAD_SCOPE,
};
use serde_json::json;

// spec: CLOUD-012
// acceptance: independent
#[test]
fn codes_states_and_reasons_match_the_contract() {
    // Tabelle F7 und die in F2, F3, F5 und F6 genannten Codes.
    let codes = [
        "unauthenticated",
        "key_revoked",
        "insufficient_scope",
        "quota_exhausted",
        "rate_limit_exceeded",
        "validation_failed",
        "not_available",
        "invalid_state",
        "temporarily_unavailable",
        "not_found",
        "too_large",
        "already_exists",
        "unsupported_file",
        "source_not_stored",
        "crawl_not_finished",
        "domain_mismatch",
        "idempotency_mismatch",
        "part_checksum_mismatch",
        "parts_missing",
        "checksum_mismatch",
        "already_completed",
    ];
    for code in codes {
        let parsed = ErrorCode::from(code);
        assert!(!matches!(parsed, ErrorCode::Unknown(_)), "{code}");
        assert_eq!(parsed.as_str(), code);
    }
    assert_eq!(ErrorCode::KNOWN.len(), codes.len());
    let states = [
        "announced",
        "received",
        "processing",
        "ready",
        "failed",
        "aborted",
        "expired",
    ];
    for state in states {
        let parsed: UploadState = serde_json::from_value(json!(state)).unwrap();
        assert!(!matches!(parsed, UploadState::Unknown(_)), "{state}");
        assert_eq!(serde_json::to_value(&parsed).unwrap(), json!(state));
    }
    assert_eq!(UploadState::KNOWN.len(), states.len());
    let reasons = [
        "source_not_stored",
        "domain_mismatch",
        "crawl_not_finished",
        "unsupported_file",
        "too_large",
        "checksum_mismatch",
        "no_pages",
        "website_not_public",
        "processing_failed",
    ];
    for reason in reasons {
        let parsed = FailReason::from(reason);
        assert!(!matches!(parsed, FailReason::Unknown(_)), "{reason}");
    }
    assert_eq!(FailReason::KNOWN.len(), reasons.len());
    assert_eq!(
        (UPLOAD_ENCODING, UPLOAD_SCOPE, SCOPE_CRAWL_WRITE),
        ("zstd", "evnxt", "crawl:write")
    );
}

// spec: CLOUD-013
// acceptance: independent
#[test]
fn only_end_states_stop_the_polling() {
    for (state, last) in [
        ("announced", false),
        ("received", false),
        ("processing", false),
        ("ready", true),
        ("failed", true),
        ("aborted", true),
        ("expired", true),
        ("voellig_neu", false),
    ] {
        assert_eq!(UploadState::from(state).is_final(), last, "{state}");
    }
    // CLOUD-012: erst mit dem bestätigten Abschluss gilt der Upload als übertragen.
    assert!(!UploadState::Announced.is_transferred());
    assert!(!UploadState::Aborted.is_transferred());
    assert!(!UploadState::Expired.is_transferred());
    assert!(UploadState::Received.is_transferred());
    assert!(UploadState::Ready.is_transferred());
}

// spec: CLOUD-012
// acceptance: independent
#[test]
fn parts_count_from_one_and_cover_the_file_without_gaps() {
    for (size, part) in [
        (1, 8_000_000),
        (8_000_000, 8_000_000),
        (8_000_001, 8_000_000),
        (15_999_999, 8_000_000),
        (10, 3),
        (u64::from(u32::MAX) * 4, 8_000_000),
    ] {
        let count = part_count(size, part);
        assert_eq!(count, size / part + u64::from(size % part != 0));
        assert_eq!(part_range(size, part, 0), None, "Teile zählen ab 1");
        let mut next = 0;
        for n in 1..=count as u32 {
            let (start, len) = part_range(size, part, n).unwrap();
            assert_eq!(start, next);
            // Nur der letzte Teil darf kleiner sein.
            if u64::from(n) < count {
                assert_eq!(len, part);
            }
            assert!(len > 0 && len <= part);
            next = start + len;
        }
        assert_eq!(next, size);
        assert_eq!(part_range(size, part, count as u32 + 1), None);
    }
}

// spec: CLOUD-001
// acceptance: independent
#[test]
fn sending_needs_exactly_the_write_scope() {
    let info = |scopes: &[&str]| -> AccountInfo {
        serde_json::from_value(json!({
            "account": {"id": "a", "name": "A"}, "scopes": scopes, "websites": [],
            "uploads": {"max_bytes": 1, "max_unpacked_bytes": 1, "part_bytes": 1}
        }))
        .unwrap()
    };
    assert!(info(&["crawl:read", "crawl:write"]).can_send());
    for scopes in [
        &[][..],
        &["crawl:read"],
        &["crawl:writer"],
        &["CRAWL:WRITE"],
    ] {
        assert!(!info(scopes).can_send(), "{scopes:?}");
    }
}

// spec: CLOUD-003
// acceptance: independent
#[test]
fn a_quota_is_only_exhausted_when_the_service_says_so() {
    let site = |quota: serde_json::Value| -> Website {
        serde_json::from_value(
            json!({"id": "w", "name": "W", "domain": "w.test", "uploads_allowed": true, "quota": quota}),
        )
        .unwrap()
    };
    assert!(site(json!({"used": 10, "limit": 10})).quota_exhausted());
    assert!(site(json!({"used": 11, "limit": 10})).quota_exhausted());
    assert!(!site(json!({"used": 9, "limit": 10})).quota_exhausted());
    for unknown in [
        json!(null),
        json!({}),
        json!({"used": 10}),
        json!({"limit": 0}),
    ] {
        assert!(!site(unknown).quota_exhausted());
    }
}

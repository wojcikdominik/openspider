//! Fehler des evnxt-Ablaufs als [`CmdError`]: `messageKey` = `err-evnxt-<code>` (Bindestriche), der Code unverändert in
//! `args.code`, Einzelheiten in weiteren Argumenten. Kein Text enthält einen Schlüssel oder den Wert eines Funds.
use os_integrations::evnxt::{EvnxtError, Halt, HaltReason, SendError};
use os_model::evnxt::{ErrorAction, ErrorCode as ServiceCode};
use os_model::CrawlState;
use os_store::share::{Finding, FindingKind, NotSendable, ShareError};
use serde_json::json;

use crate::dto::{
    CmdError, ErrorCode, EvnxtConfirmation, EvnxtFinding, EvnxtFindingKind, EvnxtHalt,
    EvnxtHaltReason, EvnxtNotSendable,
};

pub(super) fn coded(class: ErrorCode, code: &str) -> CmdError {
    CmdError::new(class, format!("err-evnxt-{}", code.replace('_', "-"))).with_arg("code", code)
}

pub(super) fn other_account() -> CmdError {
    coded(ErrorCode::Permission, "other_account")
}

pub(super) fn not_connected() -> CmdError {
    coded(ErrorCode::Permission, "not_connected")
}

pub(super) fn already_sending() -> CmdError {
    coded(ErrorCode::Busy, "already_sending")
}

/// Fehler einer einzelnen Anfrage bzw. des Schlüssels.
pub(super) fn client(e: &EvnxtError) -> CmdError {
    use ErrorCode as C;
    let error = match e {
        EvnxtError::NotConnected => return not_connected(),
        EvnxtError::SecretStore => coded(C::Io, "secret_store").retryable(),
        EvnxtError::InvalidKey => {
            let mut e = coded(C::InvalidInput, "invalid_key");
            e.field = Some("key".into());
            e
        }
        EvnxtError::InvalidAddress => coded(C::InvalidInput, "invalid_address"),
        EvnxtError::Network => coded(C::Io, "network_settings"),
        EvnxtError::Timeout(s) | EvnxtError::Stalled(s) => coded(C::Timeout, "timeout")
            .with_arg("seconds", *s)
            .retryable(),
        EvnxtError::Connection => coded(C::Io, "connection_failed").retryable(),
        EvnxtError::Redirect(status) => {
            coded(C::Io, "redirect_refused").with_arg("status", *status)
        }
        EvnxtError::UnexpectedResponse | EvnxtError::InvalidId => {
            coded(C::Io, "unexpected_response")
        }
        EvnxtError::LocalFile => coded(C::Io, "copy_lost"),
        EvnxtError::Service(service) => {
            let error = if service.action() == ErrorAction::ServiceUnavailable {
                coded(C::Io, "service_unavailable").retryable()
            } else if ServiceCode::KNOWN.contains(&service.code) {
                let class = match service.status {
                    401 | 403 => C::Permission,
                    _ => C::Io,
                };
                coded(class, service.code.as_str())
            } else {
                // Ein unbekannter Code taugt nicht als i18n-Schlüssel.
                let class = match service.status {
                    401 | 403 => C::Permission,
                    _ => C::Io,
                };
                coded(class, "rejected").with_arg("serviceCode", service.code.as_str())
            };
            let error = error
                .with_arg("status", service.status)
                .with_arg("message", service.message.as_str());
            match service.renews_at() {
                Some(at) => error.with_arg("renewsAt", at.to_db()),
                None => error,
            }
        }
    };
    error.with_detail(e.to_string())
}

/// Warum ein Vorgang endete.
pub(super) fn send(e: &SendError) -> CmdError {
    use ErrorCode as C;
    let class = match e {
        SendError::Cancelled => return CmdError::new(C::Cancelled, "err-cancelled"),
        SendError::Request(inner) => return client(inner),
        SendError::ConsentMissing
        | SendError::ConfirmationMissing(_)
        | SendError::OtherAccount
        | SendError::ScopeMissing
        | SendError::WebsiteLocked
        | SendError::QuotaExhausted { .. }
        | SendError::Copy(ShareError::Refused(_)) => C::Permission,
        SendError::AlreadySending
        | SendError::AccountBusy
        | SendError::NotSendable(NotSendable::Occupied)
        | SendError::Copy(ShareError::Busy) => C::Busy,
        SendError::NothingToResume | SendError::WebsiteUnknown => C::NotFound,
        SendError::NotSendable(_) | SendError::WebsiteMismatch | SendError::TooLarge { .. } => {
            C::InvalidInput
        }
        SendError::Internal(_) | SendError::Copy(ShareError::Structure { .. }) => C::Internal,
        SendError::Store(_) | SendError::Copy(_) => C::Store,
        _ => C::Io,
    };
    let error = coded(class, e.code());
    let error = match e {
        SendError::Halted(h) => error
            .with_arg("reason", json!(halt_reason(h.reason)))
            .with_arg("until", json!(h.until.map(|t| t.to_db())))
            .retryable(),
        SendError::ConfirmationMissing(missing) => error.with_arg(
            "confirmations",
            json!(missing.iter().map(|c| confirmation(*c)).collect::<Vec<_>>()),
        ),
        SendError::QuotaExhausted { renews_at } => {
            error.with_arg("renewsAt", json!(renews_at.map(|t| t.to_db())))
        }
        SendError::NotSendable(reason) => {
            let error = error.with_arg("reason", json!(not_sendable(*reason)));
            match reason {
                NotSendable::Occupied => error.retryable(),
                _ => error,
            }
        }
        SendError::NoSpace { needed, free } => {
            error.with_arg("needed", *needed).with_arg("free", *free)
        }
        SendError::SyncedFolder(service) => error.with_arg("service", *service),
        SendError::TooLarge { size, limit } => error
            .with_arg("size", *size)
            .with_arg("limit", json!(limit)),
        SendError::SecretUnreadable(name) => error.with_arg("integration", name.as_str()),
        SendError::Copy(ShareError::Refused(found)) => {
            error.with_arg("findings", json!(findings(found)))
        }
        SendError::Failed { reason, message } => {
            // Ein unbekannter Grund taugt nicht als i18n-Schlüssel (F7: mit `message` anzeigen).
            let known = reason
                .as_ref()
                .is_some_and(|r| os_model::evnxt::FailReason::KNOWN.contains(r));
            let error = if known {
                error
            } else {
                coded(class, "processing_failed")
            };
            error
                .with_arg("reason", json!(reason.as_ref().map(|r| r.as_str())))
                .with_arg("message", json!(message))
        }
        SendError::ChecksumMismatch
        | SendError::ServiceUnavailable
        | SendError::AccountBusy
        | SendError::AlreadySending => error.retryable(),
        _ => error,
    };
    error.with_detail(e.to_string())
}

pub(super) fn confirmation(c: os_integrations::evnxt::Confirmation) -> EvnxtConfirmation {
    use os_integrations::evnxt::Confirmation as C;
    match c {
        C::Login => EvnxtConfirmation::Login,
        C::PrivateAddress => EvnxtConfirmation::PrivateAddress,
        C::SiteCookies => EvnxtConfirmation::SiteCookies,
        C::OwnHeaders => EvnxtConfirmation::OwnHeaders,
    }
}

pub(super) fn not_sendable(reason: NotSendable) -> EvnxtNotSendable {
    use EvnxtNotSendable as D;
    match reason {
        NotSendable::ListMode => D::ListMode,
        NotSendable::NoStartUrl => D::NoStartUrl,
        NotSendable::State(CrawlState::Running) => D::Running,
        NotSendable::State(CrawlState::Paused) => D::Paused,
        NotSendable::State(CrawlState::Failed) => D::Failed,
        NotSendable::State(CrawlState::Incomplete | CrawlState::Completed) => D::Incomplete,
        NotSendable::Occupied => D::Occupied,
        NotSendable::SourceNotStored => D::SourceNotStored,
        NotSendable::NoHtmlPages => D::NoHtmlPages,
        NotSendable::HeadersNotStored => D::HeadersNotStored,
    }
}

fn halt_reason(reason: HaltReason) -> EvnxtHaltReason {
    match reason {
        HaltReason::Connection => EvnxtHaltReason::Connection,
        HaltReason::Throttled => EvnxtHaltReason::Throttled,
        HaltReason::ServiceError => EvnxtHaltReason::ServiceError,
        HaltReason::ServiceOff => EvnxtHaltReason::ServiceOff,
        HaltReason::KeyInvalid => EvnxtHaltReason::KeyInvalid,
        HaltReason::ScopeMissing => EvnxtHaltReason::ScopeMissing,
    }
}

pub(super) fn halt(h: &Halt) -> EvnxtHalt {
    EvnxtHalt {
        reason: halt_reason(h.reason),
        until: h.until.map(|t| t.to_db()),
    }
}

pub(super) fn findings(found: &[Finding]) -> Vec<EvnxtFinding> {
    found
        .iter()
        .map(|f| {
            let (kind, label) = match &f.kind {
                FindingKind::Userinfo { source } => (EvnxtFindingKind::Userinfo, source.clone()),
                FindingKind::Secret { label } => (EvnxtFindingKind::Secret, Some(label.clone())),
                FindingKind::SiteCookie => (EvnxtFindingKind::SiteCookie, None),
                FindingKind::OwnHeader { name } => {
                    (EvnxtFindingKind::OwnHeader, Some(name.clone()))
                }
            };
            EvnxtFinding {
                kind,
                label,
                table: f.table.clone(),
                column: f.column.clone(),
                count: f.count,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use os_model::evnxt::{Endpoint, FailReason, ServiceError};

    fn service(endpoint: Endpoint, status: u16, code: &str) -> EvnxtError {
        EvnxtError::Service(ServiceError {
            endpoint,
            status,
            code: ServiceCode::from(code),
            message: "Text".into(),
            fields: Default::default(),
            retry_after: None,
        })
    }

    // spec: CLOUD-001
    #[test]
    fn service_errors_carry_status_and_message_and_only_known_codes_become_keys() {
        let e = client(&service(Endpoint::Account, 401, "unauthenticated"));
        assert_eq!(e.message_key, "err-evnxt-unauthenticated");
        assert_eq!(
            (&e.args["status"], &e.args["message"]),
            (&json!(401), &json!("Text"))
        );
        let e = client(&service(Endpoint::Account, 404, "not_found"));
        assert_eq!(e.message_key, "err-evnxt-service-unavailable");
        let e = client(&service(Endpoint::Announce, 422, "mond phase"));
        assert_eq!(e.message_key, "err-evnxt-rejected");
        assert_eq!(e.args["serviceCode"], "mond phase");
        let e = client(&EvnxtError::Timeout(30));
        assert_eq!(
            (e.code, &e.args["seconds"]),
            (ErrorCode::Timeout, &json!(30))
        );
    }

    // spec: CLOUD-011
    #[test]
    fn refusals_name_table_column_count_and_origin() {
        let e = send(&SendError::Copy(ShareError::Refused(vec![Finding {
            kind: FindingKind::Secret {
                label: "Moz".into(),
            },
            table: "page_html".into(),
            column: "body".into(),
            count: 2,
        }])));
        assert_eq!(e.message_key, "err-evnxt-secrets-found");
        assert_eq!(
            e.args["findings"],
            json!([{"kind": "secret", "label": "Moz", "table": "page_html", "column": "body", "count": 2}])
        );
    }

    // spec: CLOUD-011
    #[test]
    fn the_redirecting_page_becomes_the_label_of_a_userinfo_finding() {
        let found = |source: Option<&str>| Finding {
            kind: FindingKind::Userinfo {
                source: source.map(Into::into),
            },
            table: "urls".into(),
            column: "url".into(),
            count: 1,
        };
        let dto = findings(&[found(Some("https://site.test/alt")), found(None)]);
        assert_eq!(dto[0].kind, EvnxtFindingKind::Userinfo);
        assert_eq!(dto[0].label.as_deref(), Some("https://site.test/alt"));
        assert_eq!(dto[1].label, None);
    }

    // spec: CLOUD-013
    #[test]
    fn an_unknown_failure_reason_keeps_its_message() {
        let e = send(&SendError::Failed {
            reason: Some(FailReason::from("mondphase")),
            message: Some("Der Mond stand falsch".into()),
        });
        assert_eq!(e.message_key, "err-evnxt-processing-failed");
        assert_eq!(e.args["reason"], "mondphase");
        assert_eq!(e.args["message"], "Der Mond stand falsch");
    }
}

//! `os-url` – URL-Normalisierung, Umschreibung (URL Rewriting), Include/Exclude und Segmente.
//!
//! Umsetzung von M1-P01 auf dem Modulgerüst nach M1-Plan 3.6.

pub mod compare;
pub mod metrics;
pub mod normalize;
pub mod pattern;
pub mod redact;
pub mod rewrite;
pub mod rules;
pub mod scope;

pub use compare::{compare_key, eq_for_compare};
pub use metrics::{folder_depth, url_length};
pub use normalize::{
    normalize, parse_crawl_start, parse_start_url, resolve, start_text_without_credentials,
    CrawlStart, NormUrl, UrlError,
};
pub use pattern::{PatternKey, PatternKeyer};
pub use rules::{IncludeHit, RuleDecision, RuleError, RuleKind, RuleSet, RuleWarning};
pub use scope::{registrable_domain, Scope, ScopeClass};

//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_d01_questions.rs"]
mod acceptance_d01_questions;

#[path = "../acceptance_k11_claim.rs"]
mod acceptance_k11_claim;

#[path = "../acceptance_k11_rule.rs"]
mod acceptance_k11_rule;

#[path = "../active_owner_rule.rs"]
mod active_owner_rule;

#[path = "../ai_cache.rs"]
mod ai_cache;

#[path = "../ai_requests_q00.rs"]
mod ai_requests_q00;

#[path = "../auth_profiles_crypto.rs"]
mod auth_profiles_crypto;

#[path = "../collation_os_text.rs"]
mod collation_os_text;

#[path = "../crawl_files.rs"]
mod crawl_files;

#[path = "../fix_tx_immediate.rs"]
mod fix_tx_immediate;

#[path = "../long_path_windows.rs"]
mod long_path_windows;

#[path = "../n28_encountered.rs"]
mod n28_encountered;

#[path = "../pause_merge.rs"]
mod pause_merge;

#[path = "../profiles.rs"]
mod profiles;

#[path = "../queries_links.rs"]
mod queries_links;

#[path = "../read_api_manifest.rs"]
mod read_api_manifest;

#[path = "../read_api_views.rs"]
mod read_api_views;

#[path = "../registry_management.rs"]
mod registry_management;

#[path = "../registry_performance.rs"]
mod registry_performance;

#[path = "../scale_ext_migration.rs"]
mod scale_ext_migration;

#[path = "../scale_storage.rs"]
mod scale_storage;

#[path = "../schema_sink.rs"]
mod schema_sink;

#[path = "../schema_v3_migrate.rs"]
mod schema_v3_migrate;

#[path = "../writer_counters.rs"]
mod writer_counters;

#[path = "../zielschutz_manifest.rs"]
mod zielschutz_manifest;

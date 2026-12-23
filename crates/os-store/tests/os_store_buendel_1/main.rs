//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
//! `pub mod`: Wie als eigenes Programm gelten öffentliche Hilfen einer Datei nicht als ungenutzt.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_d01_questions.rs"]
pub mod acceptance_d01_questions;

#[path = "../acceptance_ev00_journal.rs"]
pub mod acceptance_ev00_journal;

#[path = "../acceptance_ev01_copy.rs"]
pub mod acceptance_ev01_copy;

#[path = "../acceptance_k11_claim.rs"]
pub mod acceptance_k11_claim;

#[path = "../acceptance_k11_rule.rs"]
pub mod acceptance_k11_rule;

#[path = "../active_owner_rule.rs"]
pub mod active_owner_rule;

#[path = "../ai_cache.rs"]
pub mod ai_cache;

#[path = "../ai_requests_q00.rs"]
pub mod ai_requests_q00;

#[path = "../auth_profiles_crypto.rs"]
pub mod auth_profiles_crypto;

#[path = "../collation_os_text.rs"]
pub mod collation_os_text;

#[path = "../crawl_files.rs"]
pub mod crawl_files;

#[path = "../evnxt_facts.rs"]
pub mod evnxt_facts;

#[path = "../evnxt_journal.rs"]
pub mod evnxt_journal;

#[path = "../fix_tx_immediate.rs"]
pub mod fix_tx_immediate;

#[path = "../long_path_windows.rs"]
pub mod long_path_windows;

#[path = "../n28_encountered.rs"]
pub mod n28_encountered;

#[path = "../pause_merge.rs"]
pub mod pause_merge;

#[path = "../profiles.rs"]
pub mod profiles;

#[path = "../queries_links.rs"]
pub mod queries_links;

#[path = "../read_api_manifest.rs"]
pub mod read_api_manifest;

#[path = "../read_api_site_files.rs"]
pub mod read_api_site_files;

#[path = "../read_api_views.rs"]
pub mod read_api_views;

#[path = "../registry_management.rs"]
pub mod registry_management;

#[path = "../registry_performance.rs"]
pub mod registry_performance;

#[path = "../scale_ext_migration.rs"]
pub mod scale_ext_migration;

#[path = "../scale_storage.rs"]
pub mod scale_storage;

#[path = "../schema_sink.rs"]
pub mod schema_sink;

#[path = "../schema_v12.rs"]
pub mod schema_v12;

#[path = "../schema_v3_migrate.rs"]
pub mod schema_v3_migrate;

#[path = "../trap_evidence.rs"]
pub mod trap_evidence;

#[path = "../writer_counters.rs"]
pub mod writer_counters;

#[path = "../zielschutz_manifest.rs"]
pub mod zielschutz_manifest;

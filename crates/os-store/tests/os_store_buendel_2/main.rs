//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
//! `pub mod`: Wie als eigenes Programm gelten öffentliche Hilfen einer Datei nicht als ungenutzt.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_e01_embeddings.rs"]
pub mod acceptance_e01_embeddings;

#[path = "../acceptance_ev01_proof.rs"]
pub mod acceptance_ev01_proof;

#[path = "../acceptance_f01_ai_schema.rs"]
pub mod acceptance_f01_ai_schema;

#[path = "../acceptance_k05_budget_store.rs"]
pub mod acceptance_k05_budget_store;

#[path = "../acceptance_k06_ai_cache.rs"]
pub mod acceptance_k06_ai_cache;

#[path = "../acceptance_k10_requests.rs"]
pub mod acceptance_k10_requests;

#[path = "../acceptance_v01_store.rs"]
pub mod acceptance_v01_store;

#[path = "../ai_budget.rs"]
pub mod ai_budget;

#[path = "../ai_embeddings.rs"]
pub mod ai_embeddings;

#[path = "../ai_inputs_store.rs"]
pub mod ai_inputs_store;

#[path = "../ai_requests_normalized.rs"]
pub mod ai_requests_normalized;

#[path = "../compat_archive.rs"]
pub mod compat_archive;

#[path = "../n15_reclaim.rs"]
pub mod n15_reclaim;

#[path = "../profile_config.rs"]
pub mod profile_config;

#[path = "../read_api_page_views.rs"]
pub mod read_api_page_views;

#[path = "../readonly_sql_schema.rs"]
pub mod readonly_sql_schema;

#[path = "../restrictions_manifest.rs"]
pub mod restrictions_manifest;

#[path = "../scale_indexes.rs"]
pub mod scale_indexes;

#[path = "../scale_wal.rs"]
pub mod scale_wal;

#[path = "../schema_create.rs"]
pub mod schema_create;

#[path = "../schema_migrate.rs"]
pub mod schema_migrate;

#[path = "../schema_open.rs"]
pub mod schema_open;

#[path = "../schema_v3_tables.rs"]
pub mod schema_v3_tables;

#[path = "../share_copy.rs"]
pub mod share_copy;

#[path = "../view_cache_roundtrip.rs"]
pub mod view_cache_roundtrip;

#[path = "../writer_batches.rs"]
pub mod writer_batches;

#[path = "../writer_changefeed.rs"]
pub mod writer_changefeed;

#[path = "../writer_flags.rs"]
pub mod writer_flags;

#[path = "../writer_m2_roundtrip.rs"]
pub mod writer_m2_roundtrip;

#[path = "../writer_w1.rs"]
pub mod writer_w1;

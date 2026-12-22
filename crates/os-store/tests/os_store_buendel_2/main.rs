//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_f01_ai_schema.rs"]
mod acceptance_f01_ai_schema;

#[path = "../acceptance_k05_budget_store.rs"]
mod acceptance_k05_budget_store;

#[path = "../acceptance_k06_ai_cache.rs"]
mod acceptance_k06_ai_cache;

#[path = "../acceptance_k10_requests.rs"]
mod acceptance_k10_requests;

#[path = "../acceptance_v01_store.rs"]
mod acceptance_v01_store;

#[path = "../ai_budget.rs"]
mod ai_budget;

#[path = "../ai_inputs_store.rs"]
mod ai_inputs_store;

#[path = "../ai_requests_normalized.rs"]
mod ai_requests_normalized;

#[path = "../compat_archive.rs"]
mod compat_archive;

#[path = "../n15_reclaim.rs"]
mod n15_reclaim;

#[path = "../profile_config.rs"]
mod profile_config;

#[path = "../read_api_page_views.rs"]
mod read_api_page_views;

#[path = "../readonly_sql_schema.rs"]
mod readonly_sql_schema;

#[path = "../restrictions_manifest.rs"]
mod restrictions_manifest;

#[path = "../scale_indexes.rs"]
mod scale_indexes;

#[path = "../scale_wal.rs"]
mod scale_wal;

#[path = "../schema_create.rs"]
mod schema_create;

#[path = "../schema_migrate.rs"]
mod schema_migrate;

#[path = "../schema_open.rs"]
mod schema_open;

#[path = "../schema_v3_tables.rs"]
mod schema_v3_tables;

#[path = "../view_cache_roundtrip.rs"]
mod view_cache_roundtrip;

#[path = "../writer_batches.rs"]
mod writer_batches;

#[path = "../writer_changefeed.rs"]
mod writer_changefeed;

#[path = "../writer_flags.rs"]
mod writer_flags;

#[path = "../writer_m2_roundtrip.rs"]
mod writer_m2_roundtrip;

#[path = "../writer_w1.rs"]
mod writer_w1;

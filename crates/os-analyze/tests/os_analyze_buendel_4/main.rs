//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
//! `pub mod`: Wie als eigenes Programm gelten öffentliche Hilfen einer Datei nicht als ungenutzt.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_fix_segment_busy.rs"]
pub mod acceptance_fix_segment_busy;

#[path = "../acceptance_s01_robots.rs"]
pub mod acceptance_s01_robots;

#[path = "../acceptance_s02_llms_format.rs"]
pub mod acceptance_s02_llms_format;

#[path = "../aggregates_live.rs"]
pub mod aggregates_live;

#[path = "../aggregates_status.rs"]
pub mod aggregates_status;

#[path = "../analysis_trigger_stale.rs"]
pub mod analysis_trigger_stale;

#[path = "../change_detection_auto.rs"]
pub mod change_detection_auto;

#[path = "../compare_ai_v01.rs"]
pub mod compare_ai_v01;

#[path = "../compare_classify.rs"]
pub mod compare_classify;

#[path = "../fix_wal_checkpoint.rs"]
pub mod fix_wal_checkpoint;

#[path = "../framework_registry.rs"]
pub mod framework_registry;

#[path = "../framework_state.rs"]
pub mod framework_state;

#[path = "../framework_views.rs"]
pub mod framework_views;

#[path = "../framework_w1.rs"]
pub mod framework_w1;

#[path = "../graph_data.rs"]
pub mod graph_data;

#[path = "../internal_crawl_m2.rs"]
pub mod internal_crawl_m2;

#[path = "../issue_catalog_sitemaps.rs"]
pub mod issue_catalog_sitemaps;

#[path = "../issues_texts.rs"]
pub mod issues_texts;

#[path = "../link_score_b3_perf.rs"]
pub mod link_score_b3_perf;

#[path = "../link_score_m2.rs"]
pub mod link_score_m2;

#[path = "../n08_content.rs"]
pub mod n08_content;

#[path = "../n10_links.rs"]
pub mod n10_links;

#[path = "../n26_hreflang_plans.rs"]
pub mod n26_hreflang_plans;

#[path = "../pending_w1_d04.rs"]
pub mod pending_w1_d04;

#[path = "../pending_w1_d08.rs"]
pub mod pending_w1_d08;

#[path = "../search_rules.rs"]
pub mod search_rules;

#[path = "../semantic_core.rs"]
pub mod semantic_core;

#[path = "../tab_h1.rs"]
pub mod tab_h1;

#[path = "../tab_hreflang.rs"]
pub mod tab_hreflang;

#[path = "../tab_hreflang_m2.rs"]
pub mod tab_hreflang_m2;

#[path = "../tab_images_ai.rs"]
pub mod tab_images_ai;

#[path = "../tab_internal_d02.rs"]
pub mod tab_internal_d02;

#[path = "../tab_security.rs"]
pub mod tab_security;

#[path = "../tab_sitemaps_m2.rs"]
pub mod tab_sitemaps_m2;

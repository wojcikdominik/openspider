//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_fix_segment_busy.rs"]
mod acceptance_fix_segment_busy;

#[path = "../acceptance_s01_robots.rs"]
mod acceptance_s01_robots;

#[path = "../acceptance_s02_llms_format.rs"]
mod acceptance_s02_llms_format;

#[path = "../aggregates_live.rs"]
mod aggregates_live;

#[path = "../aggregates_status.rs"]
mod aggregates_status;

#[path = "../analysis_trigger_stale.rs"]
mod analysis_trigger_stale;

#[path = "../change_detection_auto.rs"]
mod change_detection_auto;

#[path = "../compare_ai_v01.rs"]
mod compare_ai_v01;

#[path = "../compare_classify.rs"]
mod compare_classify;

#[path = "../fix_wal_checkpoint.rs"]
mod fix_wal_checkpoint;

#[path = "../framework_registry.rs"]
mod framework_registry;

#[path = "../framework_state.rs"]
mod framework_state;

#[path = "../framework_views.rs"]
mod framework_views;

#[path = "../framework_w1.rs"]
mod framework_w1;

#[path = "../graph_data.rs"]
mod graph_data;

#[path = "../internal_crawl_m2.rs"]
mod internal_crawl_m2;

#[path = "../issue_catalog_sitemaps.rs"]
mod issue_catalog_sitemaps;

#[path = "../issues_texts.rs"]
mod issues_texts;

#[path = "../link_score_b3_perf.rs"]
mod link_score_b3_perf;

#[path = "../link_score_m2.rs"]
mod link_score_m2;

#[path = "../n08_content.rs"]
mod n08_content;

#[path = "../n10_links.rs"]
mod n10_links;

#[path = "../n26_hreflang_plans.rs"]
mod n26_hreflang_plans;

#[path = "../pending_w1_d04.rs"]
mod pending_w1_d04;

#[path = "../pending_w1_d08.rs"]
mod pending_w1_d08;

#[path = "../search_rules.rs"]
mod search_rules;

#[path = "../tab_h1.rs"]
mod tab_h1;

#[path = "../tab_hreflang.rs"]
mod tab_hreflang;

#[path = "../tab_hreflang_m2.rs"]
mod tab_hreflang_m2;

#[path = "../tab_internal_d02.rs"]
mod tab_internal_d02;

#[path = "../tab_security.rs"]
mod tab_security;

#[path = "../tab_sitemaps_m2.rs"]
mod tab_sitemaps_m2;

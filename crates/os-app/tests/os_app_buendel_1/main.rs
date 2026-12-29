//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
//! `pub mod`: Wie als eigenes Programm gelten öffentliche Hilfen einer Datei nicht als ungenutzt.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_e_results.rs"]
pub mod acceptance_e_results;

#[path = "../acceptance_fix_segment_busy.rs"]
pub mod acceptance_fix_segment_busy;

#[path = "../acceptance_fix_sel_mutations.rs"]
pub mod acceptance_fix_sel_mutations;

#[path = "../acceptance_g01_gemini_account.rs"]
pub mod acceptance_g01_gemini_account;

#[path = "../acceptance_lighthouse_headers_settings.rs"]
pub mod acceptance_lighthouse_headers_settings;

#[path = "../acceptance_pb_app.rs"]
pub mod acceptance_pb_app;

#[path = "../acceptance_u01_cost.rs"]
pub mod acceptance_u01_cost;

#[path = "../acceptance_u01_settings.rs"]
pub mod acceptance_u01_settings;

#[path = "../acceptance_u02.rs"]
pub mod acceptance_u02;

#[path = "../active_owner_app.rs"]
pub mod active_owner_app;

#[path = "../ai_answers_change_feed.rs"]
pub mod ai_answers_change_feed;

#[path = "../ai_cost_settings.rs"]
pub mod ai_cost_settings;

#[path = "../ai_cost_warning_n01.rs"]
pub mod ai_cost_warning_n01;

#[path = "../ai_decisions_run_status.rs"]
pub mod ai_decisions_run_status;

#[path = "../ai_decisions_run_stop.rs"]
pub mod ai_decisions_run_stop;

#[path = "../ai_log.rs"]
pub mod ai_log;

#[path = "../ai_redirects.rs"]
pub mod ai_redirects;

#[path = "../ai_search_s02.rs"]
pub mod ai_search_s02;

#[path = "../ai_suggest_alt.rs"]
pub mod ai_suggest_alt;

#[path = "../b3_diff_report.rs"]
pub mod b3_diff_report;

#[path = "../b4_ldfollow_range.rs"]
pub mod b4_ldfollow_range;

#[path = "../beta_delay.rs"]
pub mod beta_delay;

#[path = "../beta_stop.rs"]
pub mod beta_stop;

#[path = "../cmd_catalog_basic.rs"]
pub mod cmd_catalog_basic;

#[path = "../cmd_catalog_fixture.rs"]
pub mod cmd_catalog_fixture;

#[path = "../cmd_export_basic.rs"]
pub mod cmd_export_basic;

#[path = "../cmd_mcp_service.rs"]
pub mod cmd_mcp_service;

#[path = "../cmd_segment_commands.rs"]
pub mod cmd_segment_commands;

#[path = "../cmd_view_basic.rs"]
pub mod cmd_view_basic;

#[path = "../cmd_viz_snapshots.rs"]
pub mod cmd_viz_snapshots;

#[path = "../crawl_cmd_lifecycle.rs"]
pub mod crawl_cmd_lifecycle;

#[path = "../fix_tx_api.rs"]
pub mod fix_tx_api;

#[path = "../n01b_segments.rs"]
pub mod n01b_segments;

#[path = "../n25_export_catalog_cost.rs"]
pub mod n25_export_catalog_cost;

#[path = "../ops_cancel.rs"]
pub mod ops_cancel;

#[path = "../pending_w1_i01.rs"]
pub mod pending_w1_i01;

#[path = "../pending_w1_k02.rs"]
pub mod pending_w1_k02;

#[path = "../pending_w1_k07.rs"]
pub mod pending_w1_k07;

#[path = "../prepared_entries.rs"]
pub mod prepared_entries;

#[path = "../runtime_common.rs"]
pub mod runtime_common;

#[path = "../runtime_dispatch.rs"]
pub mod runtime_dispatch;

#[path = "../segment_current_rule.rs"]
pub mod segment_current_rule;

#[path = "../session_feed.rs"]
pub mod session_feed;

#[path = "../settings_ai_concurrency_n01.rs"]
pub mod settings_ai_concurrency_n01;

#[path = "../settings_ai_endpoints.rs"]
pub mod settings_ai_endpoints;

#[path = "../suggest_support.rs"]
pub mod suggest_support;

#[path = "../update_build_config.rs"]
pub mod update_build_config;

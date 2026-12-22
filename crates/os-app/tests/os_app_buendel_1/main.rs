//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_fix_segment_busy.rs"]
mod acceptance_fix_segment_busy;

#[path = "../acceptance_fix_sel_mutations.rs"]
mod acceptance_fix_sel_mutations;

#[path = "../acceptance_u01_cost.rs"]
mod acceptance_u01_cost;

#[path = "../acceptance_u01_settings.rs"]
mod acceptance_u01_settings;

#[path = "../acceptance_u02.rs"]
mod acceptance_u02;

#[path = "../active_owner_app.rs"]
mod active_owner_app;

#[path = "../ai_answers_change_feed.rs"]
mod ai_answers_change_feed;

#[path = "../ai_cost_settings.rs"]
mod ai_cost_settings;

#[path = "../ai_cost_warning_n01.rs"]
mod ai_cost_warning_n01;

#[path = "../ai_decisions_run_status.rs"]
mod ai_decisions_run_status;

#[path = "../ai_decisions_run_stop.rs"]
mod ai_decisions_run_stop;

#[path = "../ai_log.rs"]
mod ai_log;

#[path = "../ai_search_s02.rs"]
mod ai_search_s02;

#[path = "../b3_diff_report.rs"]
mod b3_diff_report;

#[path = "../b4_ldfollow_range.rs"]
mod b4_ldfollow_range;

#[path = "../beta_delay.rs"]
mod beta_delay;

#[path = "../beta_stop.rs"]
mod beta_stop;

#[path = "../cmd_catalog_basic.rs"]
mod cmd_catalog_basic;

#[path = "../cmd_catalog_fixture.rs"]
mod cmd_catalog_fixture;

#[path = "../cmd_export_basic.rs"]
mod cmd_export_basic;

#[path = "../cmd_mcp_service.rs"]
mod cmd_mcp_service;

#[path = "../cmd_segment_commands.rs"]
mod cmd_segment_commands;

#[path = "../cmd_view_basic.rs"]
mod cmd_view_basic;

#[path = "../cmd_viz_snapshots.rs"]
mod cmd_viz_snapshots;

#[path = "../crawl_cmd_lifecycle.rs"]
mod crawl_cmd_lifecycle;

#[path = "../fix_tx_api.rs"]
mod fix_tx_api;

#[path = "../n01b_segments.rs"]
mod n01b_segments;

#[path = "../n25_export_catalog_cost.rs"]
mod n25_export_catalog_cost;

#[path = "../ops_cancel.rs"]
mod ops_cancel;

#[path = "../pause_merge.rs"]
mod pause_merge;

#[path = "../pending_w1_i01.rs"]
mod pending_w1_i01;

#[path = "../pending_w1_k02.rs"]
mod pending_w1_k02;

#[path = "../pending_w1_k07.rs"]
mod pending_w1_k07;

#[path = "../quit_cmd_lifecycle.rs"]
mod quit_cmd_lifecycle;

#[path = "../runtime_common.rs"]
mod runtime_common;

#[path = "../runtime_dispatch.rs"]
mod runtime_dispatch;

#[path = "../segment_current_rule.rs"]
mod segment_current_rule;

#[path = "../session_feed.rs"]
mod session_feed;

#[path = "../settings_ai_concurrency_n01.rs"]
mod settings_ai_concurrency_n01;

#[path = "../settings_ai_endpoints.rs"]
mod settings_ai_endpoints;

#[path = "../suggest_support.rs"]
mod suggest_support;

#[path = "../update_build_config.rs"]
mod update_build_config;

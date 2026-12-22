//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_a407_consent_system_questions.rs"]
mod acceptance_a407_consent_system_questions;

#[path = "../acceptance_f02_ai_ipc.rs"]
mod acceptance_f02_ai_ipc;

#[path = "../acceptance_fix_sel_api.rs"]
mod acceptance_fix_sel_api;

#[path = "../acceptance_fix_sel_export.rs"]
mod acceptance_fix_sel_export;

#[path = "../acceptance_startfix.rs"]
mod acceptance_startfix;

#[path = "../acceptance_v01_app.rs"]
mod acceptance_v01_app;

#[path = "../acceptance_v01_mail.rs"]
mod acceptance_v01_mail;

#[path = "../ai_accounts_n2.rs"]
mod ai_accounts_n2;

#[path = "../ai_consent_suggest_dialog.rs"]
mod ai_consent_suggest_dialog;

#[path = "../ai_cost_budget.rs"]
mod ai_cost_budget;

#[path = "../ai_cost_consent.rs"]
mod ai_cost_consent;

#[path = "../ai_preview_export_multi_compare.rs"]
mod ai_preview_export_multi_compare;

#[path = "../ai_run_app.rs"]
mod ai_run_app;

#[path = "../ai_run_session.rs"]
mod ai_run_session;

#[path = "../b4_lagfix2.rs"]
mod b4_lagfix2;

#[path = "../b4_view_range.rs"]
mod b4_view_range;

#[path = "../bridge_session.rs"]
mod bridge_session;

#[path = "../cmd_api_framework.rs"]
mod cmd_api_framework;

#[path = "../cmd_api_linkmetrics.rs"]
mod cmd_api_linkmetrics;

#[path = "../cmd_api_support.rs"]
mod cmd_api_support;

#[path = "../cmd_config_runtime.rs"]
mod cmd_config_runtime;

#[path = "../cmd_copy_basic.rs"]
mod cmd_copy_basic;

#[path = "../cmd_mail_lifecycle.rs"]
mod cmd_mail_lifecycle;

#[path = "../cmd_sidebar_partition_basic.rs"]
mod cmd_sidebar_partition_basic;

#[path = "../cmd_view_session.rs"]
mod cmd_view_session;

#[path = "../crawl_cmd_analysis.rs"]
mod crawl_cmd_analysis;

#[path = "../crawl_cmd_open.rs"]
mod crawl_cmd_open;

#[path = "../crawl_future_size.rs"]
mod crawl_future_size;

#[path = "../crawls_owner_n01.rs"]
mod crawls_owner_n01;

#[path = "../dto_fixtures.rs"]
mod dto_fixtures;

#[path = "../f05_runtime.rs"]
mod f05_runtime;

#[path = "../maintenance_teardown_settings.rs"]
mod maintenance_teardown_settings;

#[path = "../n01b_fix.rs"]
mod n01b_fix;

#[path = "../n28_counts.rs"]
mod n28_counts;

#[path = "../pending_w1_k04.rs"]
mod pending_w1_k04;

#[path = "../pending_w1_k16.rs"]
mod pending_w1_k16;

#[path = "../segment_sidebar_snapshot.rs"]
mod segment_sidebar_snapshot;

#[path = "../settings_uistate.rs"]
mod settings_uistate;

#[path = "../stop_analysis_merge.rs"]
mod stop_analysis_merge;

#[path = "../stub_views.rs"]
mod stub_views;

#[path = "../u23_comparison.rs"]
mod u23_comparison;

#[path = "../update_crawl.rs"]
mod update_crawl;

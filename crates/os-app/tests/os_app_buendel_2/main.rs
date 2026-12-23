//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
//! `pub mod`: Wie als eigenes Programm gelten öffentliche Hilfen einer Datei nicht als ungenutzt.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_a407_consent_system_questions.rs"]
pub mod acceptance_a407_consent_system_questions;

#[path = "../acceptance_e_cluster.rs"]
pub mod acceptance_e_cluster;

#[path = "../acceptance_ev06_background.rs"]
pub mod acceptance_ev06_background;

#[path = "../acceptance_f02_ai_ipc.rs"]
pub mod acceptance_f02_ai_ipc;

#[path = "../acceptance_fix_sel_api.rs"]
pub mod acceptance_fix_sel_api;

#[path = "../acceptance_fix_sel_export.rs"]
pub mod acceptance_fix_sel_export;

#[path = "../acceptance_p02a_app.rs"]
pub mod acceptance_p02a_app;

#[path = "../acceptance_startfix.rs"]
pub mod acceptance_startfix;

#[path = "../acceptance_v01_app.rs"]
pub mod acceptance_v01_app;

#[path = "../acceptance_v01_mail.rs"]
pub mod acceptance_v01_mail;

#[path = "../ai_accounts_n2.rs"]
pub mod ai_accounts_n2;

#[path = "../ai_consent_suggest_dialog.rs"]
pub mod ai_consent_suggest_dialog;

#[path = "../ai_cost_budget.rs"]
pub mod ai_cost_budget;

#[path = "../ai_cost_consent.rs"]
pub mod ai_cost_consent;

#[path = "../ai_custom_endpoints.rs"]
pub mod ai_custom_endpoints;

#[path = "../ai_preview_export_multi_compare.rs"]
pub mod ai_preview_export_multi_compare;

#[path = "../ai_run_app.rs"]
pub mod ai_run_app;

#[path = "../ai_run_session.rs"]
pub mod ai_run_session;

#[path = "../ai_semantic.rs"]
pub mod ai_semantic;

#[path = "../b4_lagfix2.rs"]
pub mod b4_lagfix2;

#[path = "../b4_view_range.rs"]
pub mod b4_view_range;

#[path = "../bridge_session.rs"]
pub mod bridge_session;

#[path = "../cmd_api_framework.rs"]
pub mod cmd_api_framework;

#[path = "../cmd_api_linkmetrics.rs"]
pub mod cmd_api_linkmetrics;

#[path = "../cmd_api_support.rs"]
pub mod cmd_api_support;

#[path = "../cmd_config_runtime.rs"]
pub mod cmd_config_runtime;

#[path = "../cmd_copy_basic.rs"]
pub mod cmd_copy_basic;

#[path = "../cmd_mail_lifecycle.rs"]
pub mod cmd_mail_lifecycle;

#[path = "../cmd_sidebar_partition_basic.rs"]
pub mod cmd_sidebar_partition_basic;

#[path = "../cmd_view_session.rs"]
pub mod cmd_view_session;

#[path = "../crawl_cmd_analysis.rs"]
pub mod crawl_cmd_analysis;

#[path = "../crawl_cmd_open.rs"]
pub mod crawl_cmd_open;

#[path = "../crawl_future_size.rs"]
pub mod crawl_future_size;

#[path = "../crawls_owner_n01.rs"]
pub mod crawls_owner_n01;

#[path = "../dto_fixtures.rs"]
pub mod dto_fixtures;

#[path = "../f05_runtime.rs"]
pub mod f05_runtime;

#[path = "../maintenance_teardown_settings.rs"]
pub mod maintenance_teardown_settings;

#[path = "../n01b_fix.rs"]
pub mod n01b_fix;

#[path = "../n28_counts.rs"]
pub mod n28_counts;

#[path = "../pending_w1_k04.rs"]
pub mod pending_w1_k04;

#[path = "../pending_w1_k16.rs"]
pub mod pending_w1_k16;

#[path = "../segment_sidebar_snapshot.rs"]
pub mod segment_sidebar_snapshot;

#[path = "../settings_uistate.rs"]
pub mod settings_uistate;

#[path = "../stub_views.rs"]
pub mod stub_views;

#[path = "../u23_comparison.rs"]
pub mod u23_comparison;

#[path = "../update_crawl.rs"]
pub mod update_crawl;

//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_d06_commands.rs"]
mod acceptance_d06_commands;

#[path = "../acceptance_maintenance_teardown.rs"]
mod acceptance_maintenance_teardown;

#[path = "../acceptance_u01_consent.rs"]
mod acceptance_u01_consent;

#[path = "../acceptance_v01_e2e_fixture.rs"]
mod acceptance_v01_e2e_fixture;

#[path = "../acceptance_v01c.rs"]
mod acceptance_v01c;

#[path = "../ai_consent_focus_n01.rs"]
mod ai_consent_focus_n01;

#[path = "../ai_consent_system_questions.rs"]
mod ai_consent_system_questions;

#[path = "../ai_decisions_run.rs"]
mod ai_decisions_run;

#[path = "../ai_log_cache.rs"]
mod ai_log_cache;

#[path = "../ai_log_support.rs"]
mod ai_log_support;

#[path = "../ai_preview_export_multi.rs"]
mod ai_preview_export_multi;

#[path = "../ai_questions_d06.rs"]
mod ai_questions_d06;

#[path = "../ai_run_quit.rs"]
mod ai_run_quit;

#[path = "../ai_search_s02b.rs"]
mod ai_search_s02b;

#[path = "../ai_suggest_concurrency.rs"]
mod ai_suggest_concurrency;

#[path = "../b4_livedetail_core.rs"]
mod b4_livedetail_core;

#[path = "../b4_startfix.rs"]
mod b4_startfix;

#[path = "../beta_detail.rs"]
mod beta_detail;

#[path = "../beta_resume.rs"]
mod beta_resume;

#[path = "../bridge_ws.rs"]
mod bridge_ws;

#[path = "../cmd_auth_profiles_operations.rs"]
mod cmd_auth_profiles_operations;

#[path = "../cmd_crawls_management.rs"]
mod cmd_crawls_management;

#[path = "../cmd_search_rules.rs"]
mod cmd_search_rules;

#[path = "../cmd_sidebar_basic.rs"]
mod cmd_sidebar_basic;

#[path = "../cmd_sidebarext_queries.rs"]
mod cmd_sidebarext_queries;

#[path = "../coalescer_cadence.rs"]
mod coalescer_cadence;

#[path = "../compare_ai_v01.rs"]
mod compare_ai_v01;

#[path = "../fix_tx_analysis.rs"]
mod fix_tx_analysis;

#[path = "../manifest_contract.rs"]
mod manifest_contract;

#[path = "../n25_resume_after_open.rs"]
mod n25_resume_after_open;

#[path = "../network_cmd_independent_1211.rs"]
mod network_cmd_independent_1211;

#[path = "../pending_w1_e03.rs"]
mod pending_w1_e03;

#[path = "../pending_w1_k03.rs"]
mod pending_w1_k03;

#[path = "../pool_read.rs"]
mod pool_read;

#[path = "../rc1_recent.rs"]
mod rc1_recent;

#[path = "../render_provision.rs"]
mod render_provision;

#[path = "../robots_cmd_m2.rs"]
mod robots_cmd_m2;

#[path = "../session_common.rs"]
mod session_common;

#[path = "../update_install_flow.rs"]
mod update_install_flow;

#[path = "../update_network.rs"]
mod update_network;

#[path = "../update_stubs.rs"]
mod update_stubs;

#[path = "../write_queue_serial.rs"]
mod write_queue_serial;

#[path = "../zielschutz_app.rs"]
mod zielschutz_app;

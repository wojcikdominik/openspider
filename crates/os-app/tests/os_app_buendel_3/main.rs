//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
//! `pub mod`: Wie als eigenes Programm gelten öffentliche Hilfen einer Datei nicht als ungenutzt.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_d06_commands.rs"]
pub mod acceptance_d06_commands;

#[path = "../acceptance_e_send.rs"]
pub mod acceptance_e_send;

#[path = "../acceptance_ev06_cloud_crawl.rs"]
pub mod acceptance_ev06_cloud_crawl;

#[path = "../acceptance_maintenance_teardown.rs"]
pub mod acceptance_maintenance_teardown;

#[path = "../acceptance_u01_consent.rs"]
pub mod acceptance_u01_consent;

#[path = "../acceptance_v01_e2e_fixture.rs"]
pub mod acceptance_v01_e2e_fixture;

#[path = "../acceptance_v01c.rs"]
pub mod acceptance_v01c;

#[path = "../acceptance_whatsnew_independent.rs"]
pub mod acceptance_whatsnew_independent;

#[path = "../ai_accounts_gemini.rs"]
pub mod ai_accounts_gemini;

#[path = "../ai_consent_focus_n01.rs"]
pub mod ai_consent_focus_n01;

#[path = "../ai_consent_system_questions.rs"]
pub mod ai_consent_system_questions;

#[path = "../ai_decisions_run.rs"]
pub mod ai_decisions_run;

#[path = "../ai_log_cache.rs"]
pub mod ai_log_cache;

#[path = "../ai_log_support.rs"]
pub mod ai_log_support;

#[path = "../ai_preview_export_multi.rs"]
pub mod ai_preview_export_multi;

#[path = "../ai_prompts.rs"]
pub mod ai_prompts;

#[path = "../ai_questions_d06.rs"]
pub mod ai_questions_d06;

#[path = "../ai_run_quit.rs"]
pub mod ai_run_quit;

#[path = "../ai_search_s02b.rs"]
pub mod ai_search_s02b;

#[path = "../ai_suggest_concurrency.rs"]
pub mod ai_suggest_concurrency;

#[path = "../b4_livedetail_core.rs"]
pub mod b4_livedetail_core;

#[path = "../b4_startfix.rs"]
pub mod b4_startfix;

#[path = "../beta_detail.rs"]
pub mod beta_detail;

#[path = "../beta_resume.rs"]
pub mod beta_resume;

#[path = "../bridge_ws.rs"]
pub mod bridge_ws;

#[path = "../cmd_auth_profiles_operations.rs"]
pub mod cmd_auth_profiles_operations;

#[path = "../cmd_crawls_management.rs"]
pub mod cmd_crawls_management;

#[path = "../cmd_search_rules.rs"]
pub mod cmd_search_rules;

#[path = "../cmd_sidebar_basic.rs"]
pub mod cmd_sidebar_basic;

#[path = "../cmd_sidebarext_queries.rs"]
pub mod cmd_sidebarext_queries;

#[path = "../coalescer_cadence.rs"]
pub mod coalescer_cadence;

#[path = "../compare_ai_v01.rs"]
pub mod compare_ai_v01;

#[path = "../manifest_contract.rs"]
pub mod manifest_contract;

#[path = "../n25_resume_after_open.rs"]
pub mod n25_resume_after_open;

#[path = "../network_cmd_independent_1211.rs"]
pub mod network_cmd_independent_1211;

#[path = "../pending_w1_e03.rs"]
pub mod pending_w1_e03;

#[path = "../pending_w1_k03.rs"]
pub mod pending_w1_k03;

#[path = "../pool_read.rs"]
pub mod pool_read;

#[path = "../rc1_recent.rs"]
pub mod rc1_recent;

#[path = "../render_provision.rs"]
pub mod render_provision;

#[path = "../robots_cmd_m2.rs"]
pub mod robots_cmd_m2;

#[path = "../session_common.rs"]
pub mod session_common;

#[path = "../update_install_flow.rs"]
pub mod update_install_flow;

#[path = "../update_network.rs"]
pub mod update_network;

#[path = "../update_stubs.rs"]
pub mod update_stubs;

#[path = "../viz_cluster.rs"]
pub mod viz_cluster;

#[path = "../whatsnew.rs"]
pub mod whatsnew;

#[path = "../write_queue_serial.rs"]
pub mod write_queue_serial;

#[path = "../zielschutz_app.rs"]
pub mod zielschutz_app;

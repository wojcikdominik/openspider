//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
//! `pub mod`: Wie als eigenes Programm gelten öffentliche Hilfen einer Datei nicht als ungenutzt.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_d02b_suggest.rs"]
pub mod acceptance_d02b_suggest;

#[path = "../acceptance_e_stale.rs"]
pub mod acceptance_e_stale;

#[path = "../acceptance_fix_segment_busy_rules.rs"]
pub mod acceptance_fix_segment_busy_rules;

#[path = "../acceptance_k11_app.rs"]
pub mod acceptance_k11_app;

#[path = "../acceptance_u03_accounts.rs"]
pub mod acceptance_u03_accounts;

#[path = "../acceptance_u03_timeout.rs"]
pub mod acceptance_u03_timeout;

#[path = "../acceptance_upddlg.rs"]
pub mod acceptance_upddlg;

#[path = "../ai_accounts.rs"]
pub mod ai_accounts;

#[path = "../ai_accounts_n3.rs"]
pub mod ai_accounts_n3;

#[path = "../ai_accounts_run.rs"]
pub mod ai_accounts_run;

#[path = "../ai_accounts_support.rs"]
pub mod ai_accounts_support;

#[path = "../ai_images_app.rs"]
pub mod ai_images_app;

#[path = "../ai_run_support.rs"]
pub mod ai_run_support;

#[path = "../ai_suggest_estimate_scope.rs"]
pub mod ai_suggest_estimate_scope;

#[path = "../ai_suggest_v01.rs"]
pub mod ai_suggest_v01;

#[path = "../b4_lagfix3.rs"]
pub mod b4_lagfix3;

#[path = "../b4_unreach.rs"]
pub mod b4_unreach;

#[path = "../beta_services.rs"]
pub mod beta_services;

#[path = "../c151_debug_info.rs"]
pub mod c151_debug_info;

#[path = "../cmd_compare_basic.rs"]
pub mod cmd_compare_basic;

#[path = "../cmd_copy_page_fixture.rs"]
pub mod cmd_copy_page_fixture;

#[path = "../cmd_crawl_add_m2.rs"]
pub mod cmd_crawl_add_m2;

#[path = "../cmd_detail_basic.rs"]
pub mod cmd_detail_basic;

#[path = "../cmd_mail_delivery.rs"]
pub mod cmd_mail_delivery;

#[path = "../cmd_profile_runtime.rs"]
pub mod cmd_profile_runtime;

#[path = "../cmd_tasks_commands.rs"]
pub mod cmd_tasks_commands;

#[path = "../cmd_tasks_history.rs"]
pub mod cmd_tasks_history;

#[path = "../cmd_viz_v02.rs"]
pub mod cmd_viz_v02;

#[path = "../dto_exports.rs"]
pub mod dto_exports;

#[path = "../evnxt_app.rs"]
pub mod evnxt_app;

#[path = "../fix_sel_selection_api.rs"]
pub mod fix_sel_selection_api;

#[path = "../fix_sel_selection_crawl.rs"]
pub mod fix_sel_selection_crawl;

#[path = "../k4_106_platzhalter.rs"]
pub mod k4_106_platzhalter;

#[path = "../mcp_clients.rs"]
pub mod mcp_clients;

#[path = "../multi_export_commands.rs"]
pub mod multi_export_commands;

#[path = "../n00_stopped_state.rs"]
pub mod n00_stopped_state;

#[path = "../n01b_alpha.rs"]
pub mod n01b_alpha;

#[path = "../network_cmd_m2.rs"]
pub mod network_cmd_m2;

#[path = "../pending_w1_k06.rs"]
pub mod pending_w1_k06;

#[path = "../pending_w1_o02.rs"]
pub mod pending_w1_o02;

#[path = "../psi_local_connect_indep.rs"]
pub mod psi_local_connect_indep;

#[path = "../recrawl_ai_inputs.rs"]
pub mod recrawl_ai_inputs;

#[path = "../runtime_events.rs"]
pub mod runtime_events;

#[path = "../semantic_sets.rs"]
pub mod semantic_sets;

#[path = "../suggest_page_source.rs"]
pub mod suggest_page_source;

#[path = "../suggest_run_app.rs"]
pub mod suggest_run_app;

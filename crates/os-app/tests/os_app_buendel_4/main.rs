//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_d02b_suggest.rs"]
mod acceptance_d02b_suggest;

#[path = "../acceptance_fix_segment_busy_rules.rs"]
mod acceptance_fix_segment_busy_rules;

#[path = "../acceptance_k11_app.rs"]
mod acceptance_k11_app;

#[path = "../acceptance_u03_accounts.rs"]
mod acceptance_u03_accounts;

#[path = "../acceptance_u03_timeout.rs"]
mod acceptance_u03_timeout;

#[path = "../acceptance_upddlg.rs"]
mod acceptance_upddlg;

#[path = "../ai_accounts.rs"]
mod ai_accounts;

#[path = "../ai_accounts_n3.rs"]
mod ai_accounts_n3;

#[path = "../ai_accounts_run.rs"]
mod ai_accounts_run;

#[path = "../ai_accounts_support.rs"]
mod ai_accounts_support;

#[path = "../ai_run_support.rs"]
mod ai_run_support;

#[path = "../ai_suggest_estimate_scope.rs"]
mod ai_suggest_estimate_scope;

#[path = "../ai_suggest_v01.rs"]
mod ai_suggest_v01;

#[path = "../b4_lagfix3.rs"]
mod b4_lagfix3;

#[path = "../b4_unreach.rs"]
mod b4_unreach;

#[path = "../beta_services.rs"]
mod beta_services;

#[path = "../c151_debug_info.rs"]
mod c151_debug_info;

#[path = "../cmd_compare_basic.rs"]
mod cmd_compare_basic;

#[path = "../cmd_copy_page_fixture.rs"]
mod cmd_copy_page_fixture;

#[path = "../cmd_crawl_add_m2.rs"]
mod cmd_crawl_add_m2;

#[path = "../cmd_detail_basic.rs"]
mod cmd_detail_basic;

#[path = "../cmd_mail_delivery.rs"]
mod cmd_mail_delivery;

#[path = "../cmd_profile_runtime.rs"]
mod cmd_profile_runtime;

#[path = "../cmd_tasks_commands.rs"]
mod cmd_tasks_commands;

#[path = "../cmd_tasks_history.rs"]
mod cmd_tasks_history;

#[path = "../cmd_viz_v02.rs"]
mod cmd_viz_v02;

#[path = "../diag_bundle.rs"]
mod diag_bundle;

#[path = "../dto_exports.rs"]
mod dto_exports;

#[path = "../fix_sel_selection_api.rs"]
mod fix_sel_selection_api;

#[path = "../fix_sel_selection_crawl.rs"]
mod fix_sel_selection_crawl;

#[path = "../k4_106_platzhalter.rs"]
mod k4_106_platzhalter;

#[path = "../mcp_clients.rs"]
mod mcp_clients;

#[path = "../multi_export_commands.rs"]
mod multi_export_commands;

#[path = "../n00_stopped_state.rs"]
mod n00_stopped_state;

#[path = "../n01b_alpha.rs"]
mod n01b_alpha;

#[path = "../network_cmd_m2.rs"]
mod network_cmd_m2;

#[path = "../pending_w1_k06.rs"]
mod pending_w1_k06;

#[path = "../pending_w1_o02.rs"]
mod pending_w1_o02;

#[path = "../psi_local_connect_indep.rs"]
mod psi_local_connect_indep;

#[path = "../runtime_events.rs"]
mod runtime_events;

#[path = "../suggest_page_source.rs"]
mod suggest_page_source;

#[path = "../suggest_run_app.rs"]
mod suggest_run_app;

//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
//! `pub mod`: Wie als eigenes Programm gelten öffentliche Hilfen einer Datei nicht als ungenutzt.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../abweisungszaehler_uebersicht.rs"]
pub mod abweisungszaehler_uebersicht;

#[path = "../acceptance_d02a_export.rs"]
pub mod acceptance_d02a_export;

#[path = "../acceptance_social_tags.rs"]
pub mod acceptance_social_tags;

#[path = "../acceptance_v01_export.rs"]
pub mod acceptance_v01_export;

#[path = "../ai_prompts_export.rs"]
pub mod ai_prompts_export;

#[path = "../b3_diff_exports.rs"]
pub mod b3_diff_exports;

#[path = "../bulk_web_m2.rs"]
pub mod bulk_web_m2;

#[path = "../catalog_stubs.rs"]
pub mod catalog_stubs;

#[path = "../compare_exports.rs"]
pub mod compare_exports;

#[path = "../links_format.rs"]
pub mod links_format;

#[path = "../links_response_codes.rs"]
pub mod links_response_codes;

#[path = "../links_support.rs"]
pub mod links_support;

#[path = "../list_m2_e06.rs"]
pub mod list_m2_e06;

#[path = "../long_path_windows.rs"]
pub mod long_path_windows;

#[path = "../n11_exports.rs"]
pub mod n11_exports;

#[path = "../naming_rules.rs"]
pub mod naming_rules;

#[path = "../output_modes.rs"]
pub mod output_modes;

#[path = "../pending_w1_d12.rs"]
pub mod pending_w1_d12;

#[path = "../pending_w1_x01.rs"]
pub mod pending_w1_x01;

#[path = "../pipeline_core.rs"]
pub mod pipeline_core;

#[path = "../queued_reports.rs"]
pub mod queued_reports;

#[path = "../report_headers_m2.rs"]
pub mod report_headers_m2;

#[path = "../reports_common.rs"]
pub mod reports_common;

#[path = "../reports_issues.rs"]
pub mod reports_issues;

#[path = "../reports_overview.rs"]
pub mod reports_overview;

#[path = "../sidebar_reports.rs"]
pub mod sidebar_reports;

#[path = "../sidebar_support.rs"]
pub mod sidebar_support;

#[path = "../tab_export_view.rs"]
pub mod tab_export_view;

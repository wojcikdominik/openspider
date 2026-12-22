//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../abweisungszaehler_uebersicht.rs"]
mod abweisungszaehler_uebersicht;

#[path = "../acceptance_d02a_export.rs"]
mod acceptance_d02a_export;

#[path = "../acceptance_v01_export.rs"]
mod acceptance_v01_export;

#[path = "../b3_diff_exports.rs"]
mod b3_diff_exports;

#[path = "../bulk_web_m2.rs"]
mod bulk_web_m2;

#[path = "../catalog_stubs.rs"]
mod catalog_stubs;

#[path = "../compare_exports.rs"]
mod compare_exports;

#[path = "../links_format.rs"]
mod links_format;

#[path = "../links_response_codes.rs"]
mod links_response_codes;

#[path = "../links_support.rs"]
mod links_support;

#[path = "../list_m2_e06.rs"]
mod list_m2_e06;

#[path = "../long_path_windows.rs"]
mod long_path_windows;

#[path = "../n11_exports.rs"]
mod n11_exports;

#[path = "../naming_rules.rs"]
mod naming_rules;

#[path = "../output_modes.rs"]
mod output_modes;

#[path = "../pending_w1_d12.rs"]
mod pending_w1_d12;

#[path = "../pending_w1_x01.rs"]
mod pending_w1_x01;

#[path = "../pipeline_core.rs"]
mod pipeline_core;

#[path = "../queued_reports.rs"]
mod queued_reports;

#[path = "../report_headers_m2.rs"]
mod report_headers_m2;

#[path = "../reports_common.rs"]
mod reports_common;

#[path = "../reports_issues.rs"]
mod reports_issues;

#[path = "../reports_overview.rs"]
mod reports_overview;

#[path = "../sidebar_reports.rs"]
mod sidebar_reports;

#[path = "../sidebar_support.rs"]
mod sidebar_support;

#[path = "../tab_export_view.rs"]
mod tab_export_view;

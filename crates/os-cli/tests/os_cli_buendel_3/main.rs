//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_f02b_cli.rs"]
mod acceptance_f02b_cli;

#[path = "../acceptance_k11_cli.rs"]
mod acceptance_k11_cli;

#[path = "../acceptance_s02b_cli_report.rs"]
mod acceptance_s02b_cli_report;

#[path = "../acceptance_startfix.rs"]
mod acceptance_startfix;

#[path = "../ai_preview_exports_sheets.rs"]
mod ai_preview_exports_sheets;

#[path = "../ai_preview_exports_support.rs"]
mod ai_preview_exports_support;

#[path = "../check_update_channels.rs"]
mod check_update_channels;

#[path = "../cli_crawl.rs"]
mod cli_crawl;

#[path = "../crash_cli.rs"]
mod crash_cli;

#[path = "../diagnostics_cli.rs"]
mod diagnostics_cli;

#[path = "../ki_schalter_k4_19.rs"]
mod ki_schalter_k4_19;

#[path = "../listing_live_owner.rs"]
mod listing_live_owner;

#[path = "../m2_l01.rs"]
mod m2_l01;

#[path = "../m2_l02_compare.rs"]
mod m2_l02_compare;

#[path = "../n11_crawl_path.rs"]
mod n11_crawl_path;

#[path = "../psi_local_cli_indep.rs"]
mod psi_local_cli_indep;

#[path = "../read_views_out276.rs"]
mod read_views_out276;

#[path = "../xls_target.rs"]
mod xls_target;

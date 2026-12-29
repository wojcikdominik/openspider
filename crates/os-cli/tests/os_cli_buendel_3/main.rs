//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
//! `pub mod`: Wie als eigenes Programm gelten öffentliche Hilfen einer Datei nicht als ungenutzt.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_f02b_cli.rs"]
pub mod acceptance_f02b_cli;

#[path = "../acceptance_k11_cli.rs"]
pub mod acceptance_k11_cli;

#[path = "../acceptance_s02b_cli_report.rs"]
pub mod acceptance_s02b_cli_report;

#[path = "../acceptance_startfix.rs"]
pub mod acceptance_startfix;

#[path = "../ai_alt_export_cli.rs"]
pub mod ai_alt_export_cli;

#[path = "../ai_preview_exports_sheets.rs"]
pub mod ai_preview_exports_sheets;

#[path = "../ai_preview_exports_support.rs"]
pub mod ai_preview_exports_support;

#[path = "../check_update_channels.rs"]
pub mod check_update_channels;

#[path = "../cli_crawl.rs"]
pub mod cli_crawl;

#[path = "../crash_cli.rs"]
pub mod crash_cli;

#[path = "../diagnostics_cli.rs"]
pub mod diagnostics_cli;

#[path = "../evnxt_same_crawl.rs"]
pub mod evnxt_same_crawl;

#[path = "../ki_schalter_k4_19.rs"]
pub mod ki_schalter_k4_19;

#[path = "../listing_live_owner.rs"]
pub mod listing_live_owner;

#[path = "../m2_l01.rs"]
pub mod m2_l01;

#[path = "../m2_l02_compare.rs"]
pub mod m2_l02_compare;

#[path = "../n11_crawl_path.rs"]
pub mod n11_crawl_path;

#[path = "../prepared_entries.rs"]
pub mod prepared_entries;

#[path = "../psi_local_cli_indep.rs"]
pub mod psi_local_cli_indep;

#[path = "../read_views_out276.rs"]
pub mod read_views_out276;

#[path = "../xls_target.rs"]
pub mod xls_target;

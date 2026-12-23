//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
//! `pub mod`: Wie als eigenes Programm gelten öffentliche Hilfen einer Datei nicht als ungenutzt.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_d01b_cli.rs"]
pub mod acceptance_d01b_cli;

#[path = "../acceptance_f01_ai_cli.rs"]
pub mod acceptance_f01_ai_cli;

#[path = "../acceptance_k4_106_cli.rs"]
pub mod acceptance_k4_106_cli;

#[path = "../acceptance_k4_19_mcp.rs"]
pub mod acceptance_k4_19_mcp;

#[path = "../acceptance_s2_read_views.rs"]
pub mod acceptance_s2_read_views;

#[path = "../acceptance_whatsnew_cli.rs"]
pub mod acceptance_whatsnew_cli;

#[path = "../active_owner_cli.rs"]
pub mod active_owner_cli;

#[path = "../ai_preview_exports.rs"]
pub mod ai_preview_exports;

#[path = "../ai_run_segments.rs"]
pub mod ai_run_segments;

#[path = "../b4_startfix_mail.rs"]
pub mod b4_startfix_mail;

#[path = "../check_update.rs"]
pub mod check_update;

#[path = "../cli_config.rs"]
pub mod cli_config;

#[path = "../cli_list.rs"]
pub mod cli_list;

#[path = "../compat_archive.rs"]
pub mod compat_archive;

#[path = "../listing_management.rs"]
pub mod listing_management;

#[path = "../macos_bundle.rs"]
pub mod macos_bundle;

#[path = "../read_api_export.rs"]
pub mod read_api_export;

#[path = "../read_views_out277.rs"]
pub mod read_views_out277;

#[path = "../uninstall_cleanup.rs"]
pub mod uninstall_cleanup;

#[path = "../zielschutz_fortsetzen_cli.rs"]
pub mod zielschutz_fortsetzen_cli;

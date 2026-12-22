//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_d01b_cli.rs"]
mod acceptance_d01b_cli;

#[path = "../acceptance_f01_ai_cli.rs"]
mod acceptance_f01_ai_cli;

#[path = "../acceptance_k4_106_cli.rs"]
mod acceptance_k4_106_cli;

#[path = "../acceptance_k4_19_mcp.rs"]
mod acceptance_k4_19_mcp;

#[path = "../acceptance_s2_read_views.rs"]
mod acceptance_s2_read_views;

#[path = "../active_owner_cli.rs"]
mod active_owner_cli;

#[path = "../ai_preview_exports.rs"]
mod ai_preview_exports;

#[path = "../ai_run_segments.rs"]
mod ai_run_segments;

#[path = "../b4_startfix_mail.rs"]
mod b4_startfix_mail;

#[path = "../check_update.rs"]
mod check_update;

#[path = "../cli_config.rs"]
mod cli_config;

#[path = "../cli_list.rs"]
mod cli_list;

#[path = "../compat_archive.rs"]
mod compat_archive;

#[path = "../listing_management.rs"]
mod listing_management;

#[path = "../macos_bundle.rs"]
mod macos_bundle;

#[path = "../read_api_export.rs"]
mod read_api_export;

#[path = "../uninstall_cleanup.rs"]
mod uninstall_cleanup;

#[path = "../zielschutz_fortsetzen_cli.rs"]
mod zielschutz_fortsetzen_cli;

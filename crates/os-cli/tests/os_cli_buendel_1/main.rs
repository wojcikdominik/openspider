//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
//! `pub mod`: Wie als eigenes Programm gelten öffentliche Hilfen einer Datei nicht als ungenutzt.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_f02_ai_switch.rs"]
pub mod acceptance_f02_ai_switch;

#[path = "../acceptance_fix_segment_busy_rules_cli.rs"]
pub mod acceptance_fix_segment_busy_rules_cli;

#[path = "../acceptance_g01_gemini_cli.rs"]
pub mod acceptance_g01_gemini_cli;

#[path = "../acceptance_k4_106_mcp.rs"]
pub mod acceptance_k4_106_mcp;

#[path = "../acceptance_k4_19_cli.rs"]
pub mod acceptance_k4_19_cli;

#[path = "../acceptance_lighthouse_headers_cli.rs"]
pub mod acceptance_lighthouse_headers_cli;

#[path = "../acceptance_n01_cli.rs"]
pub mod acceptance_n01_cli;

#[path = "../acceptance_own_headers_cli.rs"]
pub mod acceptance_own_headers_cli;

#[path = "../acceptance_version.rs"]
pub mod acceptance_version;

#[path = "../ai_search_report_cli.rs"]
pub mod ai_search_report_cli;

#[path = "../auth_profiles.rs"]
pub mod auth_profiles;

#[path = "../b3_diff_cli.rs"]
pub mod b3_diff_cli;

#[path = "../browser_install.rs"]
pub mod browser_install;

#[path = "../cli_basics.rs"]
pub mod cli_basics;

#[path = "../f02_ai_names.rs"]
pub mod f02_ai_names;

#[path = "../k4_106_platzhalter.rs"]
pub mod k4_106_platzhalter;

#[path = "../m2_l02_api.rs"]
pub mod m2_l02_api;

#[path = "../m2_l02_drive.rs"]
pub mod m2_l02_drive;

#[path = "../segment_load.rs"]
pub mod segment_load;

#[path = "../update_stubs.rs"]
pub mod update_stubs;

#[path = "../zielschutz_cli.rs"]
pub mod zielschutz_cli;

//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_f02_ai_switch.rs"]
mod acceptance_f02_ai_switch;

#[path = "../acceptance_fix_segment_busy_rules_cli.rs"]
mod acceptance_fix_segment_busy_rules_cli;

#[path = "../acceptance_k4_106_mcp.rs"]
mod acceptance_k4_106_mcp;

#[path = "../acceptance_k4_19_cli.rs"]
mod acceptance_k4_19_cli;

#[path = "../acceptance_n01_cli.rs"]
mod acceptance_n01_cli;

#[path = "../acceptance_version.rs"]
mod acceptance_version;

#[path = "../ai_search_report_cli.rs"]
mod ai_search_report_cli;

#[path = "../auth_profiles.rs"]
mod auth_profiles;

#[path = "../b3_diff_cli.rs"]
mod b3_diff_cli;

#[path = "../browser_install.rs"]
mod browser_install;

#[path = "../cli_basics.rs"]
mod cli_basics;

#[path = "../f02_ai_names.rs"]
mod f02_ai_names;

#[path = "../k4_106_platzhalter.rs"]
mod k4_106_platzhalter;

#[path = "../m2_l02_api.rs"]
mod m2_l02_api;

#[path = "../m2_l02_drive.rs"]
mod m2_l02_drive;

#[path = "../segment_load.rs"]
mod segment_load;

#[path = "../update_stubs.rs"]
mod update_stubs;

#[path = "../zielschutz_cli.rs"]
mod zielschutz_cli;

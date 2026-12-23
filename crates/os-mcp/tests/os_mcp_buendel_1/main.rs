//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
//! `pub mod`: Wie als eigenes Programm gelten öffentliche Hilfen einer Datei nicht als ungenutzt.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_agent042_annotations.rs"]
pub mod acceptance_agent042_annotations;

#[path = "../acceptance_f01_ai_tools.rs"]
pub mod acceptance_f01_ai_tools;

#[path = "../acceptance_f02_ai_switch.rs"]
pub mod acceptance_f02_ai_switch;

#[path = "../acceptance_f02b_mcp.rs"]
pub mod acceptance_f02b_mcp;

#[path = "../acceptance_f02b_mcp_tools.rs"]
pub mod acceptance_f02b_mcp_tools;

#[path = "../acceptance_f1_private_addresses.rs"]
pub mod acceptance_f1_private_addresses;

#[path = "../acceptance_k11_mcp.rs"]
pub mod acceptance_k11_mcp;

#[path = "../acceptance_resume.rs"]
pub mod acceptance_resume;

#[path = "../active_owner_mcp.rs"]
pub mod active_owner_mcp;

#[path = "../agent_042_annotations.rs"]
pub mod agent_042_annotations;

#[path = "../ai_preview_tools.rs"]
pub mod ai_preview_tools;

#[path = "../ai_preview_tools_sources.rs"]
pub mod ai_preview_tools_sources;

#[path = "../audit_parameters.rs"]
pub mod audit_parameters;

#[path = "../b3_diff_tools.rs"]
pub mod b3_diff_tools;

#[path = "../f1_private_address_forms.rs"]
pub mod f1_private_address_forms;

#[path = "../k17_details.rs"]
pub mod k17_details;

#[path = "../k4_106_platzhalter.rs"]
pub mod k4_106_platzhalter;

#[path = "../ki_schalter_k4_19.rs"]
pub mod ki_schalter_k4_19;

#[path = "../m2_http.rs"]
pub mod m2_http;

#[path = "../m2_metadata.rs"]
pub mod m2_metadata;

#[path = "../prepared_entries.rs"]
pub mod prepared_entries;

#[path = "../server_print_config.rs"]
pub mod server_print_config;

#[path = "../server_process.rs"]
pub mod server_process;

#[path = "../server_protocol.rs"]
pub mod server_protocol;

#[path = "../tools_columns.rs"]
pub mod tools_columns;

#[path = "../tools_injection.rs"]
pub mod tools_injection;

#[path = "../tools_m03.rs"]
pub mod tools_m03;

#[path = "../tools_process.rs"]
pub mod tools_process;

#[path = "../tools_read.rs"]
pub mod tools_read;

#[path = "../tools_support.rs"]
pub mod tools_support;

#[path = "../zielschutz_fortsetzen_mcp.rs"]
pub mod zielschutz_fortsetzen_mcp;

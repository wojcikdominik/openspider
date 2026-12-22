//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_agent042_annotations.rs"]
mod acceptance_agent042_annotations;

#[path = "../acceptance_f01_ai_tools.rs"]
mod acceptance_f01_ai_tools;

#[path = "../acceptance_f02_ai_switch.rs"]
mod acceptance_f02_ai_switch;

#[path = "../acceptance_f02b_mcp.rs"]
mod acceptance_f02b_mcp;

#[path = "../acceptance_f02b_mcp_tools.rs"]
mod acceptance_f02b_mcp_tools;

#[path = "../acceptance_f1_private_addresses.rs"]
mod acceptance_f1_private_addresses;

#[path = "../acceptance_k11_mcp.rs"]
mod acceptance_k11_mcp;

#[path = "../acceptance_resume.rs"]
mod acceptance_resume;

#[path = "../active_owner_mcp.rs"]
mod active_owner_mcp;

#[path = "../agent_042_annotations.rs"]
mod agent_042_annotations;

#[path = "../ai_preview_tools.rs"]
mod ai_preview_tools;

#[path = "../ai_preview_tools_sources.rs"]
mod ai_preview_tools_sources;

#[path = "../audit_parameters.rs"]
mod audit_parameters;

#[path = "../b3_diff_tools.rs"]
mod b3_diff_tools;

#[path = "../f1_private_address_forms.rs"]
mod f1_private_address_forms;

#[path = "../k17_details.rs"]
mod k17_details;

#[path = "../k4_106_platzhalter.rs"]
mod k4_106_platzhalter;

#[path = "../ki_schalter_k4_19.rs"]
mod ki_schalter_k4_19;

#[path = "../m2_http.rs"]
mod m2_http;

#[path = "../m2_metadata.rs"]
mod m2_metadata;

#[path = "../server_print_config.rs"]
mod server_print_config;

#[path = "../server_process.rs"]
mod server_process;

#[path = "../server_protocol.rs"]
mod server_protocol;

#[path = "../tools_columns.rs"]
mod tools_columns;

#[path = "../tools_injection.rs"]
mod tools_injection;

#[path = "../tools_m03.rs"]
mod tools_m03;

#[path = "../tools_process.rs"]
mod tools_process;

#[path = "../tools_read.rs"]
mod tools_read;

#[path = "../tools_support.rs"]
mod tools_support;

#[path = "../zielschutz_fortsetzen_mcp.rs"]
mod zielschutz_fortsetzen_mcp;

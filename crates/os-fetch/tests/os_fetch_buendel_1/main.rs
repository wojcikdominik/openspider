//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
//! `pub mod`: Wie als eigenes Programm gelten öffentliche Hilfen einer Datei nicht als ungenutzt.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_s01_presets.rs"]
pub mod acceptance_s01_presets;

#[path = "../acceptance_s01_robots_ai_tokens.rs"]
pub mod acceptance_s01_robots_ai_tokens;

#[path = "../acceptance_s1a_address_classes.rs"]
pub mod acceptance_s1a_address_classes;

#[path = "../acceptance_s1a_protected_fetch.rs"]
pub mod acceptance_s1a_protected_fetch;

#[path = "../ai_mock_hosts.rs"]
pub mod ai_mock_hosts;

#[path = "../ai_user_agents.rs"]
pub mod ai_user_agents;

#[path = "../guard_protection.rs"]
pub mod guard_protection;

#[path = "../http_fetch.rs"]
pub mod http_fetch;

#[path = "../http_m2.rs"]
pub mod http_m2;

#[path = "../http_m2_proxy.rs"]
pub mod http_m2_proxy;

#[path = "../http_p09.rs"]
pub mod http_p09;

#[path = "../http_reason.rs"]
pub mod http_reason;

#[path = "../http_status.rs"]
pub mod http_status;

#[path = "../http_support.rs"]
pub mod http_support;

#[path = "../http_wire.rs"]
pub mod http_wire;

#[path = "../ntlm_client_cache.rs"]
pub mod ntlm_client_cache;

#[path = "../robots_gate.rs"]
pub mod robots_gate;

#[path = "../robots_parser.rs"]
pub mod robots_parser;

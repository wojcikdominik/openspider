//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_s01_presets.rs"]
mod acceptance_s01_presets;

#[path = "../acceptance_s01_robots_ai_tokens.rs"]
mod acceptance_s01_robots_ai_tokens;

#[path = "../acceptance_s1a_address_classes.rs"]
mod acceptance_s1a_address_classes;

#[path = "../acceptance_s1a_protected_fetch.rs"]
mod acceptance_s1a_protected_fetch;

#[path = "../ai_mock_hosts.rs"]
mod ai_mock_hosts;

#[path = "../ai_user_agents.rs"]
mod ai_user_agents;

#[path = "../guard_protection.rs"]
mod guard_protection;

#[path = "../http_fetch.rs"]
mod http_fetch;

#[path = "../http_m2.rs"]
mod http_m2;

#[path = "../http_m2_proxy.rs"]
mod http_m2_proxy;

#[path = "../http_p09.rs"]
mod http_p09;

#[path = "../http_reason.rs"]
mod http_reason;

#[path = "../http_status.rs"]
mod http_status;

#[path = "../http_support.rs"]
mod http_support;

#[path = "../http_wire.rs"]
mod http_wire;

#[path = "../ntlm_client_cache.rs"]
mod ntlm_client_cache;

#[path = "../robots_gate.rs"]
mod robots_gate;

#[path = "../robots_parser.rs"]
mod robots_parser;

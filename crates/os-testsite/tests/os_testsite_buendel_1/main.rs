//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_d01_hold.rs"]
mod acceptance_d01_hold;

#[path = "../ai_mock_contract.rs"]
mod ai_mock_contract;

#[path = "../ai_mock_hold.rs"]
mod ai_mock_hold;

#[path = "../ai_mock_q00.rs"]
mod ai_mock_q00;

#[path = "../ai_mock_strict.rs"]
mod ai_mock_strict;

#[path = "../ai_mock_variants.rs"]
mod ai_mock_variants;

#[path = "../golden.rs"]
mod golden;

#[path = "../hosts.rs"]
mod hosts;

#[path = "../informational.rs"]
mod informational;

#[path = "../request_log.rs"]
mod request_log;

#[path = "../route_placeholders.rs"]
mod route_placeholders;

#[path = "../routes.rs"]
mod routes;

#[path = "../serve.rs"]
mod serve;

#[path = "../synthetic.rs"]
mod synthetic;

#[path = "../tls.rs"]
mod tls;

#[path = "../tls_m2.rs"]
mod tls_m2;

#[path = "../wire_log.rs"]
mod wire_log;

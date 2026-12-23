//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
//! `pub mod`: Wie als eigenes Programm gelten öffentliche Hilfen einer Datei nicht als ungenutzt.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_d01_hold.rs"]
pub mod acceptance_d01_hold;

#[path = "../acceptance_ev02_evnxt_mock.rs"]
pub mod acceptance_ev02_evnxt_mock;

#[path = "../ai_mock_contract.rs"]
pub mod ai_mock_contract;

#[path = "../ai_mock_gemini.rs"]
pub mod ai_mock_gemini;

#[path = "../ai_mock_hold.rs"]
pub mod ai_mock_hold;

#[path = "../ai_mock_q00.rs"]
pub mod ai_mock_q00;

#[path = "../ai_mock_strict.rs"]
pub mod ai_mock_strict;

#[path = "../ai_mock_variants.rs"]
pub mod ai_mock_variants;

#[path = "../golden.rs"]
pub mod golden;

#[path = "../hosts.rs"]
pub mod hosts;

#[path = "../informational.rs"]
pub mod informational;

#[path = "../request_log.rs"]
pub mod request_log;

#[path = "../route_placeholders.rs"]
pub mod route_placeholders;

#[path = "../routes.rs"]
pub mod routes;

#[path = "../serve.rs"]
pub mod serve;

#[path = "../synthetic.rs"]
pub mod synthetic;

#[path = "../tls.rs"]
pub mod tls;

#[path = "../tls_m2.rs"]
pub mod tls_m2;

#[path = "../trap.rs"]
pub mod trap;

#[path = "../wire_log.rs"]
pub mod wire_log;

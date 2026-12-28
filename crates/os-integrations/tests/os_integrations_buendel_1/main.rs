//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
//! `pub mod`: Wie als eigenes Programm gelten öffentliche Hilfen einer Datei nicht als ungenutzt.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_ev03_answers.rs"]
pub mod acceptance_ev03_answers;

#[path = "../acceptance_ev03_flow.rs"]
pub mod acceptance_ev03_flow;

#[path = "../acceptance_lighthouse_headers.rs"]
pub mod acceptance_lighthouse_headers;

#[path = "../api_framework.rs"]
pub mod api_framework;

#[path = "../drive_support.rs"]
pub mod drive_support;

#[path = "../drive_transport.rs"]
pub mod drive_transport;

#[path = "../evnxt_client.rs"]
pub mod evnxt_client;

#[path = "../evnxt_flow.rs"]
pub mod evnxt_flow;

#[path = "../evnxt_responses.rs"]
pub mod evnxt_responses;

#[path = "../ga4_api.rs"]
pub mod ga4_api;

#[path = "../gsc_inspection.rs"]
pub mod gsc_inspection;

#[path = "../gsc_search_analytics.rs"]
pub mod gsc_search_analytics;

#[path = "../linkmetrics_providers.rs"]
pub mod linkmetrics_providers;

#[path = "../psi_local_indep.rs"]
pub mod psi_local_indep;

#[path = "../psi_parse.rs"]
pub mod psi_parse;

#[path = "../psi_remote.rs"]
pub mod psi_remote;

#[path = "../psi_settings.rs"]
pub mod psi_settings;

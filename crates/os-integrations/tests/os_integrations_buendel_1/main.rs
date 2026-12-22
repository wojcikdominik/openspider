//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../api_framework.rs"]
mod api_framework;

#[path = "../drive_support.rs"]
mod drive_support;

#[path = "../drive_transport.rs"]
mod drive_transport;

#[path = "../ga4_api.rs"]
mod ga4_api;

#[path = "../gsc_inspection.rs"]
mod gsc_inspection;

#[path = "../gsc_search_analytics.rs"]
mod gsc_search_analytics;

#[path = "../linkmetrics_providers.rs"]
mod linkmetrics_providers;

#[path = "../psi_local_indep.rs"]
mod psi_local_indep;

#[path = "../psi_parse.rs"]
mod psi_parse;

#[path = "../psi_remote.rs"]
mod psi_remote;

#[path = "../psi_settings.rs"]
mod psi_settings;

//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_a4_14_reserve.rs"]
mod acceptance_a4_14_reserve;

#[path = "../acceptance_d01_routing.rs"]
mod acceptance_d01_routing;

#[path = "../acceptance_d01b_library.rs"]
mod acceptance_d01b_library;

#[path = "../acceptance_d02b_core.rs"]
mod acceptance_d02b_core;

#[path = "../acceptance_f01_status.rs"]
mod acceptance_f01_status;

#[path = "../acceptance_k02_responses.rs"]
mod acceptance_k02_responses;

#[path = "../acceptance_k04_data.rs"]
mod acceptance_k04_data;

#[path = "../acceptance_k06_limits.rs"]
mod acceptance_k06_limits;

#[path = "../acceptance_k07_consent.rs"]
mod acceptance_k07_consent;

#[path = "../acceptance_k09_responses.rs"]
mod acceptance_k09_responses;

#[path = "../acceptance_k10_defaults.rs"]
mod acceptance_k10_defaults;

#[path = "../acceptance_k10_log.rs"]
mod acceptance_k10_log;

#[path = "../adapter_openai_decisions.rs"]
mod adapter_openai_decisions;

#[path = "../adapter_q00.rs"]
mod adapter_q00;

#[path = "../catalog_pricing.rs"]
mod catalog_pricing;

#[path = "../cost_budget.rs"]
mod cost_budget;

#[path = "../decisions_bundled_library.rs"]
mod decisions_bundled_library;

#[path = "../decisions_format.rs"]
mod decisions_format;

#[path = "../decisions_lifecycle.rs"]
mod decisions_lifecycle;

#[path = "../fix_ai_key_echo_ollama.rs"]
mod fix_ai_key_echo_ollama;

#[path = "../limits_breaker.rs"]
mod limits_breaker;

#[path = "../limits_go_durations.rs"]
mod limits_go_durations;

#[path = "../limits_retry.rs"]
mod limits_retry;

#[path = "../pending_m4_k03.rs"]
mod pending_m4_k03;

#[path = "../pending_m4_k09.rs"]
mod pending_m4_k09;

#[path = "../policy_storage.rs"]
mod policy_storage;

#[path = "../questions_library.rs"]
mod questions_library;

#[path = "../run_provider_concurrency.rs"]
mod run_provider_concurrency;

#[path = "../status_values_d05.rs"]
mod status_values_d05;

#[path = "../suggest_retry_after.rs"]
mod suggest_retry_after;

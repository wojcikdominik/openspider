//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
//! `pub mod`: Wie als eigenes Programm gelten öffentliche Hilfen einer Datei nicht als ungenutzt.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_a4_14_reserve.rs"]
pub mod acceptance_a4_14_reserve;

#[path = "../acceptance_d01_routing.rs"]
pub mod acceptance_d01_routing;

#[path = "../acceptance_d01b_library.rs"]
pub mod acceptance_d01b_library;

#[path = "../acceptance_d02b_core.rs"]
pub mod acceptance_d02b_core;

#[path = "../acceptance_f01_status.rs"]
pub mod acceptance_f01_status;

#[path = "../acceptance_g01_adapter.rs"]
pub mod acceptance_g01_adapter;

#[path = "../acceptance_k02_responses.rs"]
pub mod acceptance_k02_responses;

#[path = "../acceptance_k04_data.rs"]
pub mod acceptance_k04_data;

#[path = "../acceptance_k06_limits.rs"]
pub mod acceptance_k06_limits;

#[path = "../acceptance_k07_consent.rs"]
pub mod acceptance_k07_consent;

#[path = "../acceptance_k09_responses.rs"]
pub mod acceptance_k09_responses;

#[path = "../acceptance_k10_defaults.rs"]
pub mod acceptance_k10_defaults;

#[path = "../acceptance_k10_log.rs"]
pub mod acceptance_k10_log;

#[path = "../acceptance_p01_embed_probe.rs"]
pub mod acceptance_p01_embed_probe;

#[path = "../acceptance_pb_library.rs"]
pub mod acceptance_pb_library;

#[path = "../adapter_openai_decisions.rs"]
pub mod adapter_openai_decisions;

#[path = "../adapter_q00.rs"]
pub mod adapter_q00;

#[path = "../ai_images_run.rs"]
pub mod ai_images_run;

#[path = "../catalog_pricing.rs"]
pub mod catalog_pricing;

#[path = "../cost_budget.rs"]
pub mod cost_budget;

#[path = "../decisions_bundled_library.rs"]
pub mod decisions_bundled_library;

#[path = "../decisions_format.rs"]
pub mod decisions_format;

#[path = "../decisions_gemini.rs"]
pub mod decisions_gemini;

#[path = "../decisions_lifecycle.rs"]
pub mod decisions_lifecycle;

#[path = "../embeddings_gemini.rs"]
pub mod embeddings_gemini;

#[path = "../fix_ai_key_echo_ollama.rs"]
pub mod fix_ai_key_echo_ollama;

#[path = "../limits_breaker.rs"]
pub mod limits_breaker;

#[path = "../limits_go_durations.rs"]
pub mod limits_go_durations;

#[path = "../limits_retry.rs"]
pub mod limits_retry;

#[path = "../pending_m4_k03.rs"]
pub mod pending_m4_k03;

#[path = "../pending_m4_k09.rs"]
pub mod pending_m4_k09;

#[path = "../policy_storage.rs"]
pub mod policy_storage;

#[path = "../provider_echo.rs"]
pub mod provider_echo;

#[path = "../questions_library.rs"]
pub mod questions_library;

#[path = "../run_provider_concurrency.rs"]
pub mod run_provider_concurrency;

#[path = "../status_values_d05.rs"]
pub mod status_values_d05;

#[path = "../suggest_injection.rs"]
pub mod suggest_injection;

#[path = "../suggest_retry_after.rs"]
pub mod suggest_retry_after;

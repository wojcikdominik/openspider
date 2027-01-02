//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
//! `pub mod`: Wie als eigenes Programm gelten öffentliche Hilfen einer Datei nicht als ungenutzt.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_a4_14_run.rs"]
pub mod acceptance_a4_14_run;

#[path = "../acceptance_d01_exec.rs"]
pub mod acceptance_d01_exec;

#[path = "../acceptance_d01_format.rs"]
pub mod acceptance_d01_format;

#[path = "../acceptance_d01_library.rs"]
pub mod acceptance_d01_library;

#[path = "../acceptance_d01b_format.rs"]
pub mod acceptance_d01b_format;

#[path = "../acceptance_d03_library.rs"]
pub mod acceptance_d03_library;

#[path = "../acceptance_k01_openrouter.rs"]
pub mod acceptance_k01_openrouter;

#[path = "../acceptance_k05_log.rs"]
pub mod acceptance_k05_log;

#[path = "../acceptance_k07_redaction.rs"]
pub mod acceptance_k07_redaction;

#[path = "../acceptance_k09_anthropic.rs"]
pub mod acceptance_k09_anthropic;

#[path = "../acceptance_k09_openrouter.rs"]
pub mod acceptance_k09_openrouter;

#[path = "../acceptance_k10_cache.rs"]
pub mod acceptance_k10_cache;

#[path = "../acceptance_k10_policy.rs"]
pub mod acceptance_k10_policy;

#[path = "../acceptance_k4_20_pricing.rs"]
pub mod acceptance_k4_20_pricing;

#[path = "../acceptance_p02a_input.rs"]
pub mod acceptance_p02a_input;

#[path = "../acceptance_pb_run.rs"]
pub mod acceptance_pb_run;

#[path = "../acceptance_retry_after.rs"]
pub mod acceptance_retry_after;

#[path = "../acceptance_v02_alt_run.rs"]
pub mod acceptance_v02_alt_run;

#[path = "../adapter_anthropic.rs"]
pub mod adapter_anthropic;

#[path = "../adapter_anthropic_support.rs"]
pub mod adapter_anthropic_support;

#[path = "../adapter_ollama_breaker.rs"]
pub mod adapter_ollama_breaker;

#[path = "../budget_free_entries_n01.rs"]
pub mod budget_free_entries_n01;

#[path = "../cache_keys.rs"]
pub mod cache_keys;

#[path = "../cache_reasoning.rs"]
pub mod cache_reasoning;

#[path = "../custom_answers.rs"]
pub mod custom_answers;

#[path = "../custom_endpoint.rs"]
pub mod custom_endpoint;

#[path = "../custom_support.rs"]
pub mod custom_support;

#[path = "../decisions_input.rs"]
pub mod decisions_input;

#[path = "../decisions_pending.rs"]
pub mod decisions_pending;

#[path = "../decisions_results.rs"]
pub mod decisions_results;

#[path = "../keys.rs"]
pub mod keys;

#[path = "../library_page_type_v110.rs"]
pub mod library_page_type_v110;

#[path = "../pending_m4_k05.rs"]
pub mod pending_m4_k05;

#[path = "../redirects_gemini.rs"]
pub mod redirects_gemini;

#[path = "../run_queue.rs"]
pub mod run_queue;

#[path = "../run_queue_lifecycle.rs"]
pub mod run_queue_lifecycle;

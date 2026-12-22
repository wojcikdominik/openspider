//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_a4_14_run.rs"]
mod acceptance_a4_14_run;

#[path = "../acceptance_d01_exec.rs"]
mod acceptance_d01_exec;

#[path = "../acceptance_d01_format.rs"]
mod acceptance_d01_format;

#[path = "../acceptance_d01_library.rs"]
mod acceptance_d01_library;

#[path = "../acceptance_d01b_format.rs"]
mod acceptance_d01b_format;

#[path = "../acceptance_d03_library.rs"]
mod acceptance_d03_library;

#[path = "../acceptance_k01_openrouter.rs"]
mod acceptance_k01_openrouter;

#[path = "../acceptance_k05_log.rs"]
mod acceptance_k05_log;

#[path = "../acceptance_k07_redaction.rs"]
mod acceptance_k07_redaction;

#[path = "../acceptance_k09_anthropic.rs"]
mod acceptance_k09_anthropic;

#[path = "../acceptance_k09_openrouter.rs"]
mod acceptance_k09_openrouter;

#[path = "../acceptance_k10_cache.rs"]
mod acceptance_k10_cache;

#[path = "../acceptance_k10_policy.rs"]
mod acceptance_k10_policy;

#[path = "../acceptance_k4_20_pricing.rs"]
mod acceptance_k4_20_pricing;

#[path = "../acceptance_retry_after.rs"]
mod acceptance_retry_after;

#[path = "../adapter_anthropic.rs"]
mod adapter_anthropic;

#[path = "../adapter_anthropic_support.rs"]
mod adapter_anthropic_support;

#[path = "../adapter_ollama_breaker.rs"]
mod adapter_ollama_breaker;

#[path = "../budget_free_entries_n01.rs"]
mod budget_free_entries_n01;

#[path = "../cache_keys.rs"]
mod cache_keys;

#[path = "../cache_reasoning.rs"]
mod cache_reasoning;

#[path = "../decisions_input.rs"]
mod decisions_input;

#[path = "../decisions_pending.rs"]
mod decisions_pending;

#[path = "../decisions_results.rs"]
mod decisions_results;

#[path = "../keys.rs"]
mod keys;

#[path = "../library_page_type_v110.rs"]
mod library_page_type_v110;

#[path = "../pending_m4_k05.rs"]
mod pending_m4_k05;

#[path = "../run_queue.rs"]
mod run_queue;

#[path = "../run_queue_lifecycle.rs"]
mod run_queue_lifecycle;

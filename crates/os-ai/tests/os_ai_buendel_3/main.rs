//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_k02_decisions.rs"]
mod acceptance_k02_decisions;

#[path = "../acceptance_k03_ollama.rs"]
mod acceptance_k03_ollama;

#[path = "../acceptance_k04_choice.rs"]
mod acceptance_k04_choice;

#[path = "../acceptance_k04_keys.rs"]
mod acceptance_k04_keys;

#[path = "../acceptance_k05_reserve.rs"]
mod acceptance_k05_reserve;

#[path = "../acceptance_k06_schema.rs"]
mod acceptance_k06_schema;

#[path = "../acceptance_k09_ollama.rs"]
mod acceptance_k09_ollama;

#[path = "../acceptance_k09_reasoning_level.rs"]
mod acceptance_k09_reasoning_level;

#[path = "../acceptance_k11_run_owner.rs"]
mod acceptance_k11_run_owner;

#[path = "../acceptance_k4_73.rs"]
mod acceptance_k4_73;

#[path = "../acceptance_key_echo_adapters.rs"]
mod acceptance_key_echo_adapters;

#[path = "../ai_decisions_run_selection.rs"]
mod ai_decisions_run_selection;

#[path = "../cache_results.rs"]
mod cache_results;

#[path = "../catalog_resources.rs"]
mod catalog_resources;

#[path = "../cost_estimate_rounding.rs"]
mod cost_estimate_rounding;

#[path = "../cost_formula.rs"]
mod cost_formula;

#[path = "../cost_q00.rs"]
mod cost_q00;

#[path = "../cost_support.rs"]
mod cost_support;

#[path = "../decisions_exec.rs"]
mod decisions_exec;

#[path = "../decisions_fallback.rs"]
mod decisions_fallback;

#[path = "../limits_rates.rs"]
mod limits_rates;

#[path = "../pending_m4_k04.rs"]
mod pending_m4_k04;

#[path = "../pending_m4_k07.rs"]
mod pending_m4_k07;

#[path = "../policy_consent.rs"]
mod policy_consent;

#[path = "../run_job.rs"]
mod run_job;

#[path = "../run_owner_heartbeat.rs"]
mod run_owner_heartbeat;

#[path = "../run_queue_retention.rs"]
mod run_queue_retention;

#[path = "../schema_strict.rs"]
mod schema_strict;

#[path = "../suggest_post_pass.rs"]
mod suggest_post_pass;

#[path = "../suggest_review.rs"]
mod suggest_review;

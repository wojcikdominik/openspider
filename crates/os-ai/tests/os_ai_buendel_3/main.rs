//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
//! `pub mod`: Wie als eigenes Programm gelten öffentliche Hilfen einer Datei nicht als ungenutzt.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_k02_decisions.rs"]
pub mod acceptance_k02_decisions;

#[path = "../acceptance_k03_ollama.rs"]
pub mod acceptance_k03_ollama;

#[path = "../acceptance_k04_choice.rs"]
pub mod acceptance_k04_choice;

#[path = "../acceptance_k04_keys.rs"]
pub mod acceptance_k04_keys;

#[path = "../acceptance_k05_reserve.rs"]
pub mod acceptance_k05_reserve;

#[path = "../acceptance_k06_schema.rs"]
pub mod acceptance_k06_schema;

#[path = "../acceptance_k09_ollama.rs"]
pub mod acceptance_k09_ollama;

#[path = "../acceptance_k09_reasoning_level.rs"]
pub mod acceptance_k09_reasoning_level;

#[path = "../acceptance_k11_run_owner.rs"]
pub mod acceptance_k11_run_owner;

#[path = "../acceptance_k4_73.rs"]
pub mod acceptance_k4_73;

#[path = "../acceptance_key_echo_adapters.rs"]
pub mod acceptance_key_echo_adapters;

#[path = "../acceptance_p02a_embed.rs"]
pub mod acceptance_p02a_embed;

#[path = "../adapter_gemini.rs"]
pub mod adapter_gemini;

#[path = "../ai_decisions_run_selection.rs"]
pub mod ai_decisions_run_selection;

#[path = "../cache_results.rs"]
pub mod cache_results;

#[path = "../catalog_resources.rs"]
pub mod catalog_resources;

#[path = "../cost_estimate_rounding.rs"]
pub mod cost_estimate_rounding;

#[path = "../cost_formula.rs"]
pub mod cost_formula;

#[path = "../cost_q00.rs"]
pub mod cost_q00;

#[path = "../cost_support.rs"]
pub mod cost_support;

#[path = "../decisions_exec.rs"]
pub mod decisions_exec;

#[path = "../decisions_fallback.rs"]
pub mod decisions_fallback;

#[path = "../embeddings_own_prompt.rs"]
pub mod embeddings_own_prompt;

#[path = "../limits_rates.rs"]
pub mod limits_rates;

#[path = "../pending_m4_k04.rs"]
pub mod pending_m4_k04;

#[path = "../pending_m4_k07.rs"]
pub mod pending_m4_k07;

#[path = "../policy_consent.rs"]
pub mod policy_consent;

#[path = "../prompts_images.rs"]
pub mod prompts_images;

#[path = "../prompts_support.rs"]
pub mod prompts_support;

#[path = "../redirects.rs"]
pub mod redirects;

#[path = "../run_job.rs"]
pub mod run_job;

#[path = "../run_owner_heartbeat.rs"]
pub mod run_owner_heartbeat;

#[path = "../run_queue_retention.rs"]
pub mod run_queue_retention;

#[path = "../schema_strict.rs"]
pub mod schema_strict;

#[path = "../stop_during_wait_queue.rs"]
pub mod stop_during_wait_queue;

#[path = "../suggest_alt.rs"]
pub mod suggest_alt;

#[path = "../suggest_post_pass.rs"]
pub mod suggest_post_pass;

#[path = "../suggest_review.rs"]
pub mod suggest_review;

#[path = "../suggest_usage_missing.rs"]
pub mod suggest_usage_missing;

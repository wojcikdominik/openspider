//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
//! `pub mod`: Wie als eigenes Programm gelten öffentliche Hilfen einer Datei nicht als ungenutzt.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_d01_fallback.rs"]
pub mod acceptance_d01_fallback;

#[path = "../acceptance_d01_lifecycle.rs"]
pub mod acceptance_d01_lifecycle;

#[path = "../acceptance_d05_core.rs"]
pub mod acceptance_d05_core;

#[path = "../acceptance_g01_embeddings.rs"]
pub mod acceptance_g01_embeddings;

#[path = "../acceptance_k05_estimate.rs"]
pub mod acceptance_k05_estimate;

#[path = "../acceptance_k06_cache.rs"]
pub mod acceptance_k06_cache;

#[path = "../acceptance_k07_policies.rs"]
pub mod acceptance_k07_policies;

#[path = "../acceptance_k09_contract.rs"]
pub mod acceptance_k09_contract;

#[path = "../acceptance_k09_decisions.rs"]
pub mod acceptance_k09_decisions;

#[path = "../acceptance_p02a_run.rs"]
pub mod acceptance_p02a_run;

#[path = "../acceptance_v01_core.rs"]
pub mod acceptance_v01_core;

#[path = "../adapter_execute_detailed.rs"]
pub mod adapter_execute_detailed;

#[path = "../adapter_ollama.rs"]
pub mod adapter_ollama;

#[path = "../adapter_openai_responses.rs"]
pub mod adapter_openai_responses;

#[path = "../adapter_openai_support.rs"]
pub mod adapter_openai_support;

#[path = "../cost_q00_support.rs"]
pub mod cost_q00_support;

#[path = "../cost_reserve_cache_write.rs"]
pub mod cost_reserve_cache_write;

#[path = "../custom_run.rs"]
pub mod custom_run;

#[path = "../decisions_required_inputs.rs"]
pub mod decisions_required_inputs;

#[path = "../decisions_routing.rs"]
pub mod decisions_routing;

#[path = "../embeddings.rs"]
pub mod embeddings;

#[path = "../embeddings_run.rs"]
pub mod embeddings_run;

#[path = "../fix_k4_73.rs"]
pub mod fix_k4_73;

#[path = "../limits_network.rs"]
pub mod limits_network;

#[path = "../model_choice.rs"]
pub mod model_choice;

#[path = "../pending_m4_v01.rs"]
pub mod pending_m4_v01;

#[path = "../policy_html.rs"]
pub mod policy_html;

#[path = "../policy_mock.rs"]
pub mod policy_mock;

#[path = "../policy_redaction.rs"]
pub mod policy_redaction;

#[path = "../prompts_queue.rs"]
pub mod prompts_queue;

#[path = "../run_owner_paths.rs"]
pub mod run_owner_paths;

#[path = "../run_support.rs"]
pub mod run_support;

#[path = "../schema_validation.rs"]
pub mod schema_validation;

#[path = "../status_values_q00.rs"]
pub mod status_values_q00;

#[path = "../stop_during_wait_suggest.rs"]
pub mod stop_during_wait_suggest;

#[path = "../suggest_support.rs"]
pub mod suggest_support;

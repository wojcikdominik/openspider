//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_d01_fallback.rs"]
mod acceptance_d01_fallback;

#[path = "../acceptance_d01_lifecycle.rs"]
mod acceptance_d01_lifecycle;

#[path = "../acceptance_d05_core.rs"]
mod acceptance_d05_core;

#[path = "../acceptance_k05_estimate.rs"]
mod acceptance_k05_estimate;

#[path = "../acceptance_k06_cache.rs"]
mod acceptance_k06_cache;

#[path = "../acceptance_k07_policies.rs"]
mod acceptance_k07_policies;

#[path = "../acceptance_k09_contract.rs"]
mod acceptance_k09_contract;

#[path = "../acceptance_k09_decisions.rs"]
mod acceptance_k09_decisions;

#[path = "../acceptance_v01_core.rs"]
mod acceptance_v01_core;

#[path = "../adapter_execute_detailed.rs"]
mod adapter_execute_detailed;

#[path = "../adapter_ollama.rs"]
mod adapter_ollama;

#[path = "../adapter_openai_responses.rs"]
mod adapter_openai_responses;

#[path = "../adapter_openai_support.rs"]
mod adapter_openai_support;

#[path = "../cost_q00_support.rs"]
mod cost_q00_support;

#[path = "../cost_reserve_cache_write.rs"]
mod cost_reserve_cache_write;

#[path = "../decisions_required_inputs.rs"]
mod decisions_required_inputs;

#[path = "../decisions_routing.rs"]
mod decisions_routing;

#[path = "../embeddings.rs"]
mod embeddings;

#[path = "../fix_k4_73.rs"]
mod fix_k4_73;

#[path = "../limits_network.rs"]
mod limits_network;

#[path = "../model_choice.rs"]
mod model_choice;

#[path = "../pending_m4_v01.rs"]
mod pending_m4_v01;

#[path = "../policy_html.rs"]
mod policy_html;

#[path = "../policy_mock.rs"]
mod policy_mock;

#[path = "../policy_redaction.rs"]
mod policy_redaction;

#[path = "../run_owner_paths.rs"]
mod run_owner_paths;

#[path = "../run_support.rs"]
mod run_support;

#[path = "../schema_validation.rs"]
mod schema_validation;

#[path = "../status_values_q00.rs"]
mod status_values_q00;

#[path = "../suggest_support.rs"]
mod suggest_support;

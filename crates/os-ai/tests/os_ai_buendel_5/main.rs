//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_d01_input.rs"]
mod acceptance_d01_input;

#[path = "../acceptance_f01_preview.rs"]
mod acceptance_f01_preview;

#[path = "../acceptance_fix111_page_type.rs"]
mod acceptance_fix111_page_type;

#[path = "../acceptance_k01_anthropic.rs"]
mod acceptance_k01_anthropic;

#[path = "../acceptance_k03_embeddings.rs"]
mod acceptance_k03_embeddings;

#[path = "../acceptance_k04_catalog.rs"]
mod acceptance_k04_catalog;

#[path = "../acceptance_k09_mock.rs"]
mod acceptance_k09_mock;

#[path = "../acceptance_k10_cost.rs"]
mod acceptance_k10_cost;

#[path = "../acceptance_k10_limits.rs"]
mod acceptance_k10_limits;

#[path = "../acceptance_k10_status.rs"]
mod acceptance_k10_status;

#[path = "../acceptance_k4_20_defaults.rs"]
mod acceptance_k4_20_defaults;

#[path = "../acceptance_key_echo_ollama.rs"]
mod acceptance_key_echo_ollama;

#[path = "../acceptance_key_echo_run.rs"]
mod acceptance_key_echo_run;

#[path = "../acceptance_v01_mock.rs"]
mod acceptance_v01_mock;

#[path = "../adapter_openrouter.rs"]
mod adapter_openrouter;

#[path = "../contract_q00.rs"]
mod contract_q00;

#[path = "../cost_estimate.rs"]
mod cost_estimate;

#[path = "../cost_log.rs"]
mod cost_log;

#[path = "../decisions_library.rs"]
mod decisions_library;

#[path = "../decisions_support.rs"]
mod decisions_support;

#[path = "../library_image_questions_n01.rs"]
mod library_image_questions_n01;

#[path = "../model_choice_confirmed.rs"]
mod model_choice_confirmed;

#[path = "../pending_m4_k01.rs"]
mod pending_m4_k01;

#[path = "../pending_m4_k06.rs"]
mod pending_m4_k06;

#[path = "../provider_matrix.rs"]
mod provider_matrix;

#[path = "../status_values.rs"]
mod status_values;

#[path = "../status_values_n01.rs"]
mod status_values_n01;

#[path = "../suggest_mock.rs"]
mod suggest_mock;

#[path = "../suggest_refusal_n01.rs"]
mod suggest_refusal_n01;

#[path = "../suggest_rounds.rs"]
mod suggest_rounds;

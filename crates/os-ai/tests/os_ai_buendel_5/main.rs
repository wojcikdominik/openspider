//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
//! `pub mod`: Wie als eigenes Programm gelten öffentliche Hilfen einer Datei nicht als ungenutzt.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_d01_input.rs"]
pub mod acceptance_d01_input;

#[path = "../acceptance_f01_preview.rs"]
pub mod acceptance_f01_preview;

#[path = "../acceptance_fix111_page_type.rs"]
pub mod acceptance_fix111_page_type;

#[path = "../acceptance_g01_run.rs"]
pub mod acceptance_g01_run;

#[path = "../acceptance_k01_anthropic.rs"]
pub mod acceptance_k01_anthropic;

#[path = "../acceptance_k03_embeddings.rs"]
pub mod acceptance_k03_embeddings;

#[path = "../acceptance_k04_catalog.rs"]
pub mod acceptance_k04_catalog;

#[path = "../acceptance_k09_mock.rs"]
pub mod acceptance_k09_mock;

#[path = "../acceptance_k10_cost.rs"]
pub mod acceptance_k10_cost;

#[path = "../acceptance_k10_limits.rs"]
pub mod acceptance_k10_limits;

#[path = "../acceptance_k10_status.rs"]
pub mod acceptance_k10_status;

#[path = "../acceptance_k4_20_defaults.rs"]
pub mod acceptance_k4_20_defaults;

#[path = "../acceptance_key_echo_ollama.rs"]
pub mod acceptance_key_echo_ollama;

#[path = "../acceptance_key_echo_run.rs"]
pub mod acceptance_key_echo_run;

#[path = "../acceptance_p02a_queue.rs"]
pub mod acceptance_p02a_queue;

#[path = "../acceptance_pb_tester.rs"]
pub mod acceptance_pb_tester;

#[path = "../acceptance_v01_mock.rs"]
pub mod acceptance_v01_mock;

#[path = "../acceptance_v02_rules.rs"]
pub mod acceptance_v02_rules;

#[path = "../adapter_openrouter.rs"]
pub mod adapter_openrouter;

#[path = "../ai_images_prepare.rs"]
pub mod ai_images_prepare;

#[path = "../contract_q00.rs"]
pub mod contract_q00;

#[path = "../cost_estimate.rs"]
pub mod cost_estimate;

#[path = "../cost_log.rs"]
pub mod cost_log;

#[path = "../decisions_library.rs"]
pub mod decisions_library;

#[path = "../decisions_support.rs"]
pub mod decisions_support;

#[path = "../fix_usage_missing.rs"]
pub mod fix_usage_missing;

#[path = "../library_image_questions_n01.rs"]
pub mod library_image_questions_n01;

#[path = "../model_choice_confirmed.rs"]
pub mod model_choice_confirmed;

#[path = "../pending_m4_k01.rs"]
pub mod pending_m4_k01;

#[path = "../pending_m4_k06.rs"]
pub mod pending_m4_k06;

#[path = "../prompts_run.rs"]
pub mod prompts_run;

#[path = "../provider_matrix.rs"]
pub mod provider_matrix;

#[path = "../status_values.rs"]
pub mod status_values;

#[path = "../status_values_n01.rs"]
pub mod status_values_n01;

#[path = "../stop_during_wait.rs"]
pub mod stop_during_wait;

#[path = "../suggest_mock.rs"]
pub mod suggest_mock;

#[path = "../suggest_refusal_n01.rs"]
pub mod suggest_refusal_n01;

#[path = "../suggest_rounds.rs"]
pub mod suggest_rounds;

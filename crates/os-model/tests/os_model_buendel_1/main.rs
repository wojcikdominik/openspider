//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
//! `pub mod`: Wie als eigenes Programm gelten öffentliche Hilfen einer Datei nicht als ungenutzt.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_ev00_contract.rs"]
pub mod acceptance_ev00_contract;

#[path = "../acceptance_f01_ai_config.rs"]
pub mod acceptance_f01_ai_config;

#[path = "../acceptance_k05_ledger.rs"]
pub mod acceptance_k05_ledger;

#[path = "../acceptance_p02a_prompts.rs"]
pub mod acceptance_p02a_prompts;

#[path = "../ai_suggestion_options.rs"]
pub mod ai_suggestion_options;

#[path = "../build_number.rs"]
pub mod build_number;

#[path = "../c151_connections.rs"]
pub mod c151_connections;

#[path = "../compat_archive.rs"]
pub mod compat_archive;

#[path = "../config_io.rs"]
pub mod config_io;

#[path = "../config_prepared.rs"]
pub mod config_prepared;

#[path = "../config_s45.rs"]
pub mod config_s45;

#[path = "../config_schema.rs"]
pub mod config_schema;

#[path = "../config_set.rs"]
pub mod config_set;

#[path = "../config_v2.rs"]
pub mod config_v2;

#[path = "../config_validate.rs"]
pub mod config_validate;

#[path = "../ext_namespaces.rs"]
pub mod ext_namespaces;

#[path = "../indexability_order.rs"]
pub mod indexability_order;

#[path = "../model_config.rs"]
pub mod model_config;

#[path = "../model_enums.rs"]
pub mod model_enums;

#[path = "../model_indexability.rs"]
pub mod model_indexability;

#[path = "../model_time.rs"]
pub mod model_time;

#[path = "../model_write_m2.rs"]
pub mod model_write_m2;

#[path = "../progress_roundtrip.rs"]
pub mod progress_roundtrip;

#[path = "../psi_local_config_indep.rs"]
pub mod psi_local_config_indep;

#[path = "../settings_split.rs"]
pub mod settings_split;

#[path = "../settings_update.rs"]
pub mod settings_update;

#[path = "../w1_contracts.rs"]
pub mod w1_contracts;

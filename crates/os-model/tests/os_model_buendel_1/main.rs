//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_f01_ai_config.rs"]
mod acceptance_f01_ai_config;

#[path = "../acceptance_k05_ledger.rs"]
mod acceptance_k05_ledger;

#[path = "../ai_suggestion_options.rs"]
mod ai_suggestion_options;

#[path = "../build_number.rs"]
mod build_number;

#[path = "../c151_connections.rs"]
mod c151_connections;

#[path = "../compat_archive.rs"]
mod compat_archive;

#[path = "../config_io.rs"]
mod config_io;

#[path = "../config_schema.rs"]
mod config_schema;

#[path = "../config_set.rs"]
mod config_set;

#[path = "../config_v2.rs"]
mod config_v2;

#[path = "../config_validate.rs"]
mod config_validate;

#[path = "../ext_namespaces.rs"]
mod ext_namespaces;

#[path = "../indexability_order.rs"]
mod indexability_order;

#[path = "../model_config.rs"]
mod model_config;

#[path = "../model_enums.rs"]
mod model_enums;

#[path = "../model_indexability.rs"]
mod model_indexability;

#[path = "../model_time.rs"]
mod model_time;

#[path = "../model_write_m2.rs"]
mod model_write_m2;

#[path = "../progress_roundtrip.rs"]
mod progress_roundtrip;

#[path = "../psi_local_config_indep.rs"]
mod psi_local_config_indep;

#[path = "../settings_split.rs"]
mod settings_split;

#[path = "../settings_update.rs"]
mod settings_update;

#[path = "../w1_contracts.rs"]
mod w1_contracts;

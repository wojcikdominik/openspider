//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
//! `pub mod`: Wie als eigenes Programm gelten öffentliche Hilfen einer Datei nicht als ungenutzt.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_e01_semantic.rs"]
pub mod acceptance_e01_semantic;

#[path = "../acceptance_s01_catalog.rs"]
pub mod acceptance_s01_catalog;

#[path = "../acceptance_s02b_catalog.rs"]
pub mod acceptance_s02b_catalog;

#[path = "../acceptance_v01_tab.rs"]
pub mod acceptance_v01_tab;

#[path = "../aggregates_fixture.rs"]
pub mod aggregates_fixture;

#[path = "../catalog_split.rs"]
pub mod catalog_split;

#[path = "../change_detection_fixture.rs"]
pub mod change_detection_fixture;

#[path = "../filters_registry.rs"]
pub mod filters_registry;

#[path = "../fix_tx_immediate.rs"]
pub mod fix_tx_immediate;

#[path = "../graph_limits.rs"]
pub mod graph_limits;

#[path = "../graph_overlay.rs"]
pub mod graph_overlay;

#[path = "../issue_catalog_accessibility.rs"]
pub mod issue_catalog_accessibility;

#[path = "../issue_catalog_analytics.rs"]
pub mod issue_catalog_analytics;

#[path = "../issue_catalog_pagespeed.rs"]
pub mod issue_catalog_pagespeed;

#[path = "../k83_duplicate_plans.rs"]
pub mod k83_duplicate_plans;

#[path = "../n09_technical.rs"]
pub mod n09_technical;

#[path = "../near_dup_d02.rs"]
pub mod near_dup_d02;

#[path = "../pending_w1_d12.rs"]
pub mod pending_w1_d12;

#[path = "../pending_w1_e04.rs"]
pub mod pending_w1_e04;

#[path = "../pending_w1_k16.rs"]
pub mod pending_w1_k16;

#[path = "../semantic_scale.rs"]
pub mod semantic_scale;

#[path = "../semantic_step.rs"]
pub mod semantic_step;

#[path = "../tab_custom_search.rs"]
pub mod tab_custom_search;

#[path = "../tab_directives_m2.rs"]
pub mod tab_directives_m2;

#[path = "../tab_duplicates.rs"]
pub mod tab_duplicates;

#[path = "../tab_h2.rs"]
pub mod tab_h2;

#[path = "../tab_images_m2.rs"]
pub mod tab_images_m2;

#[path = "../tab_internal.rs"]
pub mod tab_internal;

#[path = "../tab_links_m2.rs"]
pub mod tab_links_m2;

#[path = "../tab_links_support.rs"]
pub mod tab_links_support;

#[path = "../tab_meta_m2.rs"]
pub mod tab_meta_m2;

#[path = "../tab_pagination_m2.rs"]
pub mod tab_pagination_m2;

#[path = "../tab_response_codes_m2.rs"]
pub mod tab_response_codes_m2;

#[path = "../tab_search_console.rs"]
pub mod tab_search_console;

#[path = "../view_session_large.rs"]
pub mod view_session_large;

//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_s01_catalog.rs"]
mod acceptance_s01_catalog;

#[path = "../acceptance_s02b_catalog.rs"]
mod acceptance_s02b_catalog;

#[path = "../acceptance_v01_tab.rs"]
mod acceptance_v01_tab;

#[path = "../aggregates_fixture.rs"]
mod aggregates_fixture;

#[path = "../catalog_split.rs"]
mod catalog_split;

#[path = "../change_detection_fixture.rs"]
mod change_detection_fixture;

#[path = "../filters_registry.rs"]
mod filters_registry;

#[path = "../fix_tx_immediate.rs"]
mod fix_tx_immediate;

#[path = "../graph_limits.rs"]
mod graph_limits;

#[path = "../graph_overlay.rs"]
mod graph_overlay;

#[path = "../issue_catalog_accessibility.rs"]
mod issue_catalog_accessibility;

#[path = "../issue_catalog_analytics.rs"]
mod issue_catalog_analytics;

#[path = "../issue_catalog_pagespeed.rs"]
mod issue_catalog_pagespeed;

#[path = "../k83_duplicate_plans.rs"]
mod k83_duplicate_plans;

#[path = "../n09_technical.rs"]
mod n09_technical;

#[path = "../near_dup_d02.rs"]
mod near_dup_d02;

#[path = "../pending_w1_d12.rs"]
mod pending_w1_d12;

#[path = "../pending_w1_e04.rs"]
mod pending_w1_e04;

#[path = "../pending_w1_k16.rs"]
mod pending_w1_k16;

#[path = "../tab_custom_search.rs"]
mod tab_custom_search;

#[path = "../tab_directives_m2.rs"]
mod tab_directives_m2;

#[path = "../tab_duplicates.rs"]
mod tab_duplicates;

#[path = "../tab_h2.rs"]
mod tab_h2;

#[path = "../tab_images_m2.rs"]
mod tab_images_m2;

#[path = "../tab_internal.rs"]
mod tab_internal;

#[path = "../tab_links_m2.rs"]
mod tab_links_m2;

#[path = "../tab_links_support.rs"]
mod tab_links_support;

#[path = "../tab_meta_m2.rs"]
mod tab_meta_m2;

#[path = "../tab_pagination_m2.rs"]
mod tab_pagination_m2;

#[path = "../tab_response_codes_m2.rs"]
mod tab_response_codes_m2;

#[path = "../tab_search_console.rs"]
mod tab_search_console;

#[path = "../view_session_large.rs"]
mod view_session_large;

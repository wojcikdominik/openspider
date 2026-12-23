//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
//! `pub mod`: Wie als eigenes Programm gelten öffentliche Hilfen einer Datei nicht als ungenutzt.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_d02a_tab.rs"]
pub mod acceptance_d02a_tab;

#[path = "../ai_search_robots.rs"]
pub mod ai_search_robots;

#[path = "../change_detection.rs"]
pub mod change_detection;

#[path = "../change_detection_notifications.rs"]
pub mod change_detection_notifications;

#[path = "../compare_common.rs"]
pub mod compare_common;

#[path = "../compare_links.rs"]
pub mod compare_links;

#[path = "../framework_common.rs"]
pub mod framework_common;

#[path = "../issue_catalog_mobile.rs"]
pub mod issue_catalog_mobile;

#[path = "../issue_catalog_validation.rs"]
pub mod issue_catalog_validation;

#[path = "../issues_catalog.rs"]
pub mod issues_catalog;

#[path = "../n10_security.rs"]
pub mod n10_security;

#[path = "../n22_parity.rs"]
pub mod n22_parity;

#[path = "../n28_pagination_plans.rs"]
pub mod n28_pagination_plans;

#[path = "../pending_m4_s01.rs"]
pub mod pending_m4_s01;

#[path = "../pending_w1_d07.rs"]
pub mod pending_w1_d07;

#[path = "../semantic_step.rs"]
pub mod semantic_step;

#[path = "../semantic_cluster.rs"]
pub mod semantic_cluster;

#[path = "../semantic_stored.rs"]
pub mod semantic_stored;

#[path = "../tab_analytics.rs"]
pub mod tab_analytics;

#[path = "../tab_canonicals.rs"]
pub mod tab_canonicals;

#[path = "../tab_canonicals_m2.rs"]
pub mod tab_canonicals_m2;

#[path = "../tab_change_detection.rs"]
pub mod tab_change_detection;

#[path = "../tab_content_d02.rs"]
pub mod tab_content_d02;

#[path = "../tab_external.rs"]
pub mod tab_external;

#[path = "../tab_indexability.rs"]
pub mod tab_indexability;

#[path = "../tab_internal_api.rs"]
pub mod tab_internal_api;

#[path = "../tab_meta.rs"]
pub mod tab_meta;

#[path = "../tab_mobile.rs"]
pub mod tab_mobile;

#[path = "../tab_security_m2.rs"]
pub mod tab_security_m2;

#[path = "../tab_structured_data.rs"]
pub mod tab_structured_data;

#[path = "../tab_titles.rs"]
pub mod tab_titles;

#[path = "../tab_url.rs"]
pub mod tab_url;

#[path = "../tab_validation.rs"]
pub mod tab_validation;

#[path = "../tab_validation_benchmark.rs"]
pub mod tab_validation_benchmark;

#[path = "../view_session_fixture.rs"]
pub mod view_session_fixture;

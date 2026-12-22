//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_d02a_tab.rs"]
mod acceptance_d02a_tab;

#[path = "../ai_search_robots.rs"]
mod ai_search_robots;

#[path = "../change_detection.rs"]
mod change_detection;

#[path = "../change_detection_notifications.rs"]
mod change_detection_notifications;

#[path = "../compare_common.rs"]
mod compare_common;

#[path = "../compare_links.rs"]
mod compare_links;

#[path = "../framework_common.rs"]
mod framework_common;

#[path = "../issue_catalog_mobile.rs"]
mod issue_catalog_mobile;

#[path = "../issue_catalog_validation.rs"]
mod issue_catalog_validation;

#[path = "../issues_catalog.rs"]
mod issues_catalog;

#[path = "../n10_security.rs"]
mod n10_security;

#[path = "../n22_parity.rs"]
mod n22_parity;

#[path = "../n28_pagination_plans.rs"]
mod n28_pagination_plans;

#[path = "../pending_m4_s01.rs"]
mod pending_m4_s01;

#[path = "../pending_w1_d07.rs"]
mod pending_w1_d07;

#[path = "../tab_analytics.rs"]
mod tab_analytics;

#[path = "../tab_canonicals.rs"]
mod tab_canonicals;

#[path = "../tab_canonicals_m2.rs"]
mod tab_canonicals_m2;

#[path = "../tab_change_detection.rs"]
mod tab_change_detection;

#[path = "../tab_content_d02.rs"]
mod tab_content_d02;

#[path = "../tab_external.rs"]
mod tab_external;

#[path = "../tab_indexability.rs"]
mod tab_indexability;

#[path = "../tab_internal_api.rs"]
mod tab_internal_api;

#[path = "../tab_meta.rs"]
mod tab_meta;

#[path = "../tab_mobile.rs"]
mod tab_mobile;

#[path = "../tab_security_m2.rs"]
mod tab_security_m2;

#[path = "../tab_structured_data.rs"]
mod tab_structured_data;

#[path = "../tab_titles.rs"]
mod tab_titles;

#[path = "../tab_url.rs"]
mod tab_url;

#[path = "../tab_validation.rs"]
mod tab_validation;

#[path = "../tab_validation_benchmark.rs"]
mod tab_validation_benchmark;

#[path = "../view_session_fixture.rs"]
mod view_session_fixture;

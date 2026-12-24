//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
//! `pub mod`: Wie als eigenes Programm gelten öffentliche Hilfen einer Datei nicht als ungenutzt.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_e01_ann.rs"]
pub mod acceptance_e01_ann;

#[path = "../acceptance_e02_cluster.rs"]
pub mod acceptance_e02_cluster;

#[path = "../acceptance_f01_ai_tabs.rs"]
pub mod acceptance_f01_ai_tabs;

#[path = "../acceptance_fix_segment_busy_rules.rs"]
pub mod acceptance_fix_segment_busy_rules;

#[path = "../acceptance_fix_segment_busy_rules_current.rs"]
pub mod acceptance_fix_segment_busy_rules_current;

#[path = "../aggregates_benchmark.rs"]
pub mod aggregates_benchmark;

#[path = "../ai_preview_tabs.rs"]
pub mod ai_preview_tabs;

#[path = "../ai_search_catalog.rs"]
pub mod ai_search_catalog;

#[path = "../ai_search_llms.rs"]
pub mod ai_search_llms;

#[path = "../analysis_trigger_hook.rs"]
pub mod analysis_trigger_hook;

#[path = "../b3_diff.rs"]
pub mod b3_diff;

#[path = "../compare_mapping.rs"]
pub mod compare_mapping;

#[path = "../external_budget_status.rs"]
pub mod external_budget_status;

#[path = "../framework_names.rs"]
pub mod framework_names;

#[path = "../graph_dirs.rs"]
pub mod graph_dirs;

#[path = "../graph_fixture.rs"]
pub mod graph_fixture;

#[path = "../issue_catalog_search_console.rs"]
pub mod issue_catalog_search_console;

#[path = "../issue_catalog_structured_data.rs"]
pub mod issue_catalog_structured_data;

#[path = "../n07_onpage.rs"]
pub mod n07_onpage;

#[path = "../n14_links.rs"]
pub mod n14_links;

#[path = "../n25_hreflang_scaling.rs"]
pub mod n25_hreflang_scaling;

#[path = "../pending_w1_d06.rs"]
pub mod pending_w1_d06;

#[path = "../pending_w1_d11.rs"]
pub mod pending_w1_d11;

#[path = "../prepared_entries.rs"]
pub mod prepared_entries;

#[path = "../serp_edits.rs"]
pub mod serp_edits;

#[path = "../size_without_headers.rs"]
pub mod size_without_headers;

#[path = "../tab_ai_prompts.rs"]
pub mod tab_ai_prompts;

#[path = "../tab_content.rs"]
pub mod tab_content;

#[path = "../tab_custom_extraction.rs"]
pub mod tab_custom_extraction;

#[path = "../tab_directives.rs"]
pub mod tab_directives;

#[path = "../tab_images.rs"]
pub mod tab_images;

#[path = "../tab_javascript_support.rs"]
pub mod tab_javascript_support;

#[path = "../tab_link_metrics.rs"]
pub mod tab_link_metrics;

#[path = "../tab_links.rs"]
pub mod tab_links;

#[path = "../tab_pagespeed.rs"]
pub mod tab_pagespeed;

#[path = "../tab_response_codes.rs"]
pub mod tab_response_codes;

#[path = "../tab_sitemaps.rs"]
pub mod tab_sitemaps;

#[path = "../tab_structured_data_validation.rs"]
pub mod tab_structured_data_validation;

#[path = "../tab_url_m2.rs"]
pub mod tab_url_m2;

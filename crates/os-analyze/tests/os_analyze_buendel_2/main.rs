//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_f01_ai_tabs.rs"]
mod acceptance_f01_ai_tabs;

#[path = "../acceptance_fix_segment_busy_rules.rs"]
mod acceptance_fix_segment_busy_rules;

#[path = "../acceptance_fix_segment_busy_rules_current.rs"]
mod acceptance_fix_segment_busy_rules_current;

#[path = "../aggregates_benchmark.rs"]
mod aggregates_benchmark;

#[path = "../ai_preview_tabs.rs"]
mod ai_preview_tabs;

#[path = "../ai_search_catalog.rs"]
mod ai_search_catalog;

#[path = "../ai_search_llms.rs"]
mod ai_search_llms;

#[path = "../analysis_trigger_hook.rs"]
mod analysis_trigger_hook;

#[path = "../b3_diff.rs"]
mod b3_diff;

#[path = "../compare_mapping.rs"]
mod compare_mapping;

#[path = "../framework_names.rs"]
mod framework_names;

#[path = "../graph_dirs.rs"]
mod graph_dirs;

#[path = "../graph_fixture.rs"]
mod graph_fixture;

#[path = "../issue_catalog_search_console.rs"]
mod issue_catalog_search_console;

#[path = "../issue_catalog_structured_data.rs"]
mod issue_catalog_structured_data;

#[path = "../n07_onpage.rs"]
mod n07_onpage;

#[path = "../n14_links.rs"]
mod n14_links;

#[path = "../n25_hreflang_scaling.rs"]
mod n25_hreflang_scaling;

#[path = "../pending_w1_d06.rs"]
mod pending_w1_d06;

#[path = "../pending_w1_d11.rs"]
mod pending_w1_d11;

#[path = "../serp_edits.rs"]
mod serp_edits;

#[path = "../tab_content.rs"]
mod tab_content;

#[path = "../tab_custom_extraction.rs"]
mod tab_custom_extraction;

#[path = "../tab_directives.rs"]
mod tab_directives;

#[path = "../tab_images.rs"]
mod tab_images;

#[path = "../tab_javascript_support.rs"]
mod tab_javascript_support;

#[path = "../tab_link_metrics.rs"]
mod tab_link_metrics;

#[path = "../tab_links.rs"]
mod tab_links;

#[path = "../tab_pagespeed.rs"]
mod tab_pagespeed;

#[path = "../tab_response_codes.rs"]
mod tab_response_codes;

#[path = "../tab_sitemaps.rs"]
mod tab_sitemaps;

#[path = "../tab_structured_data_validation.rs"]
mod tab_structured_data_validation;

#[path = "../tab_url_m2.rs"]
mod tab_url_m2;

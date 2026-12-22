//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../bulk_links_m2.rs"]
mod bulk_links_m2;

#[path = "../bulk_links_m2_support.rs"]
mod bulk_links_m2_support;

#[path = "../bulk_web_support.rs"]
mod bulk_web_support;

#[path = "../catalog_wiring.rs"]
mod catalog_wiring;

#[path = "../crawl_path_reports.rs"]
mod crawl_path_reports;

#[path = "../csv_header_scope.rs"]
mod csv_header_scope;

#[path = "../detail_m2.rs"]
mod detail_m2;

#[path = "../links_detail.rs"]
mod links_detail;

#[path = "../n10_anchor_text.rs"]
mod n10_anchor_text;

#[path = "../page_content_ndjson.rs"]
mod page_content_ndjson;

#[path = "../paths_fs.rs"]
mod paths_fs;

#[path = "../pipeline_m2.rs"]
mod pipeline_m2;

#[path = "../report_cookies_m2.rs"]
mod report_cookies_m2;

#[path = "../reports_ai_search.rs"]
mod reports_ai_search;

#[path = "../reports_prereq.rs"]
mod reports_prereq;

#[path = "../reports_redirects.rs"]
mod reports_redirects;

#[path = "../segment_exports.rs"]
mod segment_exports;

#[path = "../sitemap_gen.rs"]
mod sitemap_gen;

#[path = "../sitemap_gen_m2.rs"]
mod sitemap_gen_m2;

#[path = "../sitemap_xsd.rs"]
mod sitemap_xsd;

#[path = "../target_gsheet_export.rs"]
mod target_gsheet_export;

#[path = "../timeseries_reports.rs"]
mod timeseries_reports;

#[path = "../xlsx_cells.rs"]
mod xlsx_cells;

#[path = "../xlsx_m2.rs"]
mod xlsx_m2;

#[path = "../xlsx_structure.rs"]
mod xlsx_structure;

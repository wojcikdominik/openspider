//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
//! `pub mod`: Wie als eigenes Programm gelten öffentliche Hilfen einer Datei nicht als ungenutzt.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_social_checks.rs"]
pub mod acceptance_social_checks;

#[path = "../acceptance_social_images.rs"]
pub mod acceptance_social_images;

#[path = "../bulk_links_m2.rs"]
pub mod bulk_links_m2;

#[path = "../bulk_links_m2_support.rs"]
pub mod bulk_links_m2_support;

#[path = "../bulk_web_support.rs"]
pub mod bulk_web_support;

#[path = "../catalog_wiring.rs"]
pub mod catalog_wiring;

#[path = "../crawl_path_reports.rs"]
pub mod crawl_path_reports;

#[path = "../csv_header_scope.rs"]
pub mod csv_header_scope;

#[path = "../detail_m2.rs"]
pub mod detail_m2;

#[path = "../links_detail.rs"]
pub mod links_detail;

#[path = "../n10_anchor_text.rs"]
pub mod n10_anchor_text;

#[path = "../page_content_ndjson.rs"]
pub mod page_content_ndjson;

#[path = "../paths_fs.rs"]
pub mod paths_fs;

#[path = "../pipeline_m2.rs"]
pub mod pipeline_m2;

#[path = "../prepared_exports.rs"]
pub mod prepared_exports;

#[path = "../report_cookies_m2.rs"]
pub mod report_cookies_m2;

#[path = "../reports_ai_search.rs"]
pub mod reports_ai_search;

#[path = "../reports_prereq.rs"]
pub mod reports_prereq;

#[path = "../reports_redirects.rs"]
pub mod reports_redirects;

#[path = "../segment_exports.rs"]
pub mod segment_exports;

#[path = "../sitemap_gen.rs"]
pub mod sitemap_gen;

#[path = "../sitemap_gen_m2.rs"]
pub mod sitemap_gen_m2;

#[path = "../sitemap_xsd.rs"]
pub mod sitemap_xsd;

#[path = "../target_gsheet_export.rs"]
pub mod target_gsheet_export;

#[path = "../timeseries_reports.rs"]
pub mod timeseries_reports;

#[path = "../xlsx_cells.rs"]
pub mod xlsx_cells;

#[path = "../xlsx_m2.rs"]
pub mod xlsx_m2;

#[path = "../xlsx_structure.rs"]
pub mod xlsx_structure;

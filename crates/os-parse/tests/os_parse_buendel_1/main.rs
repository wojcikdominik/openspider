//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
//! `pub mod`: Wie als eigenes Programm gelten öffentliche Hilfen einer Datei nicht als ungenutzt.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../alternates_m2.rs"]
pub mod alternates_m2;

#[path = "../bookmarks_m2.rs"]
pub mod bookmarks_m2;

#[path = "../canonical_extract.rs"]
pub mod canonical_extract;

#[path = "../canonical_m2.rs"]
pub mod canonical_m2;

#[path = "../canonical_pagination.rs"]
pub mod canonical_pagination;

#[path = "../charset_decode.rs"]
pub mod charset_decode;

#[path = "../content_area.rs"]
pub mod content_area;

#[path = "../content_d02.rs"]
pub mod content_d02;

#[path = "../crawlability_m2.rs"]
pub mod crawlability_m2;

#[path = "../css_extract.rs"]
pub mod css_extract;

#[path = "../custom_extract_parse.rs"]
pub mod custom_extract_parse;

#[path = "../custom_search_regions.rs"]
pub mod custom_search_regions;

#[path = "../directives_effective.rs"]
pub mod directives_effective;

#[path = "../directives_m2.rs"]
pub mod directives_m2;

#[path = "../directives_meta.rs"]
pub mod directives_meta;

#[path = "../directives_xrobots.rs"]
pub mod directives_xrobots;

#[path = "../dom_head.rs"]
pub mod dom_head;

#[path = "../elements_extract.rs"]
pub mod elements_extract;

#[path = "../elements_m2.rs"]
pub mod elements_m2;

#[path = "../elements_parse_html.rs"]
pub mod elements_parse_html;

#[path = "../head_paths.rs"]
pub mod head_paths;

#[path = "../hreflang_codes.rs"]
pub mod hreflang_codes;

#[path = "../hreflang_extract.rs"]
pub mod hreflang_extract;

#[path = "../hreflang_m2.rs"]
pub mod hreflang_m2;

#[path = "../images_instances.rs"]
pub mod images_instances;

#[path = "../images_m2.rs"]
pub mod images_m2;

#[path = "../link_position_rules.rs"]
pub mod link_position_rules;

#[path = "../links_attrs.rs"]
pub mod links_attrs;

#[path = "../links_resources.rs"]
pub mod links_resources;

#[path = "../links_sources.rs"]
pub mod links_sources;

#[path = "../links_url_resolve.rs"]
pub mod links_url_resolve;

#[path = "../n07_onpage.rs"]
pub mod n07_onpage;

#[path = "../n08_content.rs"]
pub mod n08_content;

#[path = "../n09_annotations.rs"]
pub mod n09_annotations;

#[path = "../n10_security.rs"]
pub mod n10_security;

#[path = "../pagination_m2.rs"]
pub mod pagination_m2;

#[path = "../pdf_d02.rs"]
pub mod pdf_d02;

#[path = "../pdf_meta.rs"]
pub mod pdf_meta;

#[path = "../pending_w1_d01.rs"]
pub mod pending_w1_d01;

#[path = "../pixel_font_tables.rs"]
pub mod pixel_font_tables;

#[path = "../pixel_license.rs"]
pub mod pixel_license;

#[path = "../pixel_serp.rs"]
pub mod pixel_serp;

#[path = "../pixel_width.rs"]
pub mod pixel_width;

#[path = "../readability_d02.rs"]
pub mod readability_d02;

#[path = "../refresh_variants.rs"]
pub mod refresh_variants;

#[path = "../sd_extraction.rs"]
pub mod sd_extraction;

#[path = "../security_facts.rs"]
pub mod security_facts;

#[path = "../sitemap_gzip.rs"]
pub mod sitemap_gzip;

#[path = "../sitemap_hreflang.rs"]
pub mod sitemap_hreflang;

#[path = "../sitemap_m2.rs"]
pub mod sitemap_m2;

#[path = "../sitemap_urlset.rs"]
pub mod sitemap_urlset;

#[path = "../switches_m2.rs"]
pub mod switches_m2;

#[path = "../text_normalize.rs"]
pub mod text_normalize;

#[path = "../validation_tokens.rs"]
pub mod validation_tokens;

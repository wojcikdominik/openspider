//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../alternates_m2.rs"]
mod alternates_m2;

#[path = "../bookmarks_m2.rs"]
mod bookmarks_m2;

#[path = "../canonical_extract.rs"]
mod canonical_extract;

#[path = "../canonical_m2.rs"]
mod canonical_m2;

#[path = "../canonical_pagination.rs"]
mod canonical_pagination;

#[path = "../charset_decode.rs"]
mod charset_decode;

#[path = "../content_area.rs"]
mod content_area;

#[path = "../content_d02.rs"]
mod content_d02;

#[path = "../crawlability_m2.rs"]
mod crawlability_m2;

#[path = "../css_extract.rs"]
mod css_extract;

#[path = "../custom_extract_parse.rs"]
mod custom_extract_parse;

#[path = "../custom_search_regions.rs"]
mod custom_search_regions;

#[path = "../directives_effective.rs"]
mod directives_effective;

#[path = "../directives_m2.rs"]
mod directives_m2;

#[path = "../directives_meta.rs"]
mod directives_meta;

#[path = "../directives_xrobots.rs"]
mod directives_xrobots;

#[path = "../dom_head.rs"]
mod dom_head;

#[path = "../elements_extract.rs"]
mod elements_extract;

#[path = "../elements_m2.rs"]
mod elements_m2;

#[path = "../elements_parse_html.rs"]
mod elements_parse_html;

#[path = "../head_paths.rs"]
mod head_paths;

#[path = "../hreflang_codes.rs"]
mod hreflang_codes;

#[path = "../hreflang_extract.rs"]
mod hreflang_extract;

#[path = "../hreflang_m2.rs"]
mod hreflang_m2;

#[path = "../images_instances.rs"]
mod images_instances;

#[path = "../images_m2.rs"]
mod images_m2;

#[path = "../link_position_rules.rs"]
mod link_position_rules;

#[path = "../links_attrs.rs"]
mod links_attrs;

#[path = "../links_resources.rs"]
mod links_resources;

#[path = "../links_sources.rs"]
mod links_sources;

#[path = "../links_url_resolve.rs"]
mod links_url_resolve;

#[path = "../n07_onpage.rs"]
mod n07_onpage;

#[path = "../n08_content.rs"]
mod n08_content;

#[path = "../n09_annotations.rs"]
mod n09_annotations;

#[path = "../n10_security.rs"]
mod n10_security;

#[path = "../pagination_m2.rs"]
mod pagination_m2;

#[path = "../pdf_d02.rs"]
mod pdf_d02;

#[path = "../pdf_meta.rs"]
mod pdf_meta;

#[path = "../pending_w1_d01.rs"]
mod pending_w1_d01;

#[path = "../pixel_font_tables.rs"]
mod pixel_font_tables;

#[path = "../pixel_license.rs"]
mod pixel_license;

#[path = "../pixel_serp.rs"]
mod pixel_serp;

#[path = "../pixel_width.rs"]
mod pixel_width;

#[path = "../readability_d02.rs"]
mod readability_d02;

#[path = "../refresh_variants.rs"]
mod refresh_variants;

#[path = "../sd_extraction.rs"]
mod sd_extraction;

#[path = "../security_facts.rs"]
mod security_facts;

#[path = "../sitemap_gzip.rs"]
mod sitemap_gzip;

#[path = "../sitemap_hreflang.rs"]
mod sitemap_hreflang;

#[path = "../sitemap_m2.rs"]
mod sitemap_m2;

#[path = "../sitemap_urlset.rs"]
mod sitemap_urlset;

#[path = "../switches_m2.rs"]
mod switches_m2;

#[path = "../text_normalize.rs"]
mod text_normalize;

#[path = "../validation_tokens.rs"]
mod validation_tokens;

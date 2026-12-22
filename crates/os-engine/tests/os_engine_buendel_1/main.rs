//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_d01b_first_title.rs"]
mod acceptance_d01b_first_title;

#[path = "../acceptance_k11_engine.rs"]
mod acceptance_k11_engine;

#[path = "../ai_input_render.rs"]
mod ai_input_render;

#[path = "../ai_queue_hook.rs"]
mod ai_queue_hook;

#[path = "../connections_per_host.rs"]
mod connections_per_host;

#[path = "../core_m2_limits.rs"]
mod core_m2_limits;

#[path = "../core_m2_transport.rs"]
mod core_m2_transport;

#[path = "../core_redirects.rs"]
mod core_redirects;

#[path = "../core_robots.rs"]
mod core_robots;

#[path = "../core_support.rs"]
mod core_support;

#[path = "../core_writer.rs"]
mod core_writer;

#[path = "../decide_crawl.rs"]
mod decide_crawl;

#[path = "../host_pace_independent_1211.rs"]
mod host_pace_independent_1211;

#[path = "../host_pace_m2.rs"]
mod host_pace_m2;

#[path = "../hreflang_crawl_m2.rs"]
mod hreflang_crawl_m2;

#[path = "../lifecycle_determinism.rs"]
mod lifecycle_determinism;

#[path = "../lifecycle_hook.rs"]
mod lifecycle_hook;

#[path = "../lifecycle_list.rs"]
mod lifecycle_list;

#[path = "../lifecycle_pause.rs"]
mod lifecycle_pause;

#[path = "../lifecycle_support.rs"]
mod lifecycle_support;

#[path = "../list_m2.rs"]
mod list_m2;

#[path = "../pending_w1_d02.rs"]
mod pending_w1_d02;

#[path = "../perf_backpressure.rs"]
mod perf_backpressure;

#[path = "../recompute_d06_directives.rs"]
mod recompute_d06_directives;

#[path = "../recompute_e01_hash.rs"]
mod recompute_e01_hash;

#[path = "../recompute_w1.rs"]
mod recompute_w1;

#[path = "../render_links.rs"]
mod render_links;

#[path = "../robots_step_visibility.rs"]
mod robots_step_visibility;

#[path = "../serp_m2.rs"]
mod serp_m2;

#[path = "../sitemap_ingest_m2.rs"]
mod sitemap_ingest_m2;

#[path = "../w1_review.rs"]
mod w1_review;

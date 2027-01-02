//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
//! `pub mod`: Wie als eigenes Programm gelten öffentliche Hilfen einer Datei nicht als ungenutzt.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../acceptance_d01b_first_title.rs"]
pub mod acceptance_d01b_first_title;

#[path = "../acceptance_k11_engine.rs"]
pub mod acceptance_k11_engine;

#[path = "../acceptance_own_headers.rs"]
pub mod acceptance_own_headers;

#[path = "../acceptance_p02a_pages.rs"]
pub mod acceptance_p02a_pages;

#[path = "../acceptance_s4b_echte_seiten.rs"]
pub mod acceptance_s4b_echte_seiten;

#[path = "../acceptance_s5b_ressourcen.rs"]
pub mod acceptance_s5b_ressourcen;

#[path = "../ai_images_loader.rs"]
pub mod ai_images_loader;

#[path = "../ai_input_render.rs"]
pub mod ai_input_render;

#[path = "../ai_queue_hook.rs"]
pub mod ai_queue_hook;

#[path = "../connections_per_host.rs"]
pub mod connections_per_host;

#[path = "../core_m2_limits.rs"]
pub mod core_m2_limits;

#[path = "../core_m2_transport.rs"]
pub mod core_m2_transport;

#[path = "../core_redirects.rs"]
pub mod core_redirects;

#[path = "../core_robots.rs"]
pub mod core_robots;

#[path = "../core_support.rs"]
pub mod core_support;

#[path = "../core_writer.rs"]
pub mod core_writer;

#[path = "../decide_crawl.rs"]
pub mod decide_crawl;

#[path = "../external_budget.rs"]
pub mod external_budget;

#[path = "../fallenwaechter.rs"]
pub mod fallenwaechter;

#[path = "../fundament_s45.rs"]
pub mod fundament_s45;

#[path = "../host_pace_independent_1211.rs"]
pub mod host_pace_independent_1211;

#[path = "../host_pace_m2.rs"]
pub mod host_pace_m2;

#[path = "../hreflang_crawl_m2.rs"]
pub mod hreflang_crawl_m2;

#[path = "../lifecycle_determinism.rs"]
pub mod lifecycle_determinism;

#[path = "../lifecycle_hook.rs"]
pub mod lifecycle_hook;

#[path = "../lifecycle_list.rs"]
pub mod lifecycle_list;

#[path = "../lifecycle_pause.rs"]
pub mod lifecycle_pause;

#[path = "../lifecycle_support.rs"]
pub mod lifecycle_support;

#[path = "../list_m2.rs"]
pub mod list_m2;

#[path = "../musterdeckel.rs"]
pub mod musterdeckel;

#[path = "../pending_w1_d02.rs"]
pub mod pending_w1_d02;

#[path = "../perf_backpressure.rs"]
pub mod perf_backpressure;

#[path = "../prompt_input.rs"]
pub mod prompt_input;

#[path = "../recompute_d06_directives.rs"]
pub mod recompute_d06_directives;

#[path = "../recompute_e01_hash.rs"]
pub mod recompute_e01_hash;

#[path = "../recompute_w1.rs"]
pub mod recompute_w1;

#[path = "../render_links.rs"]
pub mod render_links;

#[path = "../resource_limits.rs"]
pub mod resource_limits;

#[path = "../robots_step_visibility.rs"]
pub mod robots_step_visibility;

#[path = "../serp_m2.rs"]
pub mod serp_m2;

#[path = "../sitemap_ingest_m2.rs"]
pub mod sitemap_ingest_m2;

#[path = "../w1_review.rs"]
pub mod w1_review;

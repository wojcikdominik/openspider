//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../abweisungszaehler.rs"]
mod abweisungszaehler;

#[path = "../acceptance_s1a_redirect_crawl.rs"]
mod acceptance_s1a_redirect_crawl;

#[path = "../active_owner_engine.rs"]
mod active_owner_engine;

#[path = "../add_urls_m2.rs"]
mod add_urls_m2;

#[path = "../ai_input_first_title.rs"]
mod ai_input_first_title;

#[path = "../ai_queue_inputs.rs"]
mod ai_queue_inputs;

#[path = "../b4_resume.rs"]
mod b4_resume;

#[path = "../core_canonical_targets.rs"]
mod core_canonical_targets;

#[path = "../core_depth.rs"]
mod core_depth;

#[path = "../core_m2_switches.rs"]
mod core_m2_switches;

#[path = "../core_scope.rs"]
mod core_scope;

#[path = "../core_sitemap.rs"]
mod core_sitemap;

#[path = "../core_stop.rs"]
mod core_stop;

#[path = "../crawl_151_acceptance.rs"]
mod crawl_151_acceptance;

#[path = "../decide_fixtures.rs"]
mod decide_fixtures;

#[path = "../lifecycle_rescan.rs"]
mod lifecycle_rescan;

#[path = "../lifecycle_sitemaps.rs"]
mod lifecycle_sitemaps;

#[path = "../link_positions_store.rs"]
mod link_positions_store;

#[path = "../n10_frontier.rs"]
mod n10_frontier;

#[path = "../n28_encountered.rs"]
mod n28_encountered;

#[path = "../pending_w1_e01.rs"]
mod pending_w1_e01;

#[path = "../perf_memory.rs"]
mod perf_memory;

#[path = "../perf_store.rs"]
mod perf_store;

#[path = "../read_views_out276.rs"]
mod read_views_out276;

#[path = "../recompute_d02_content.rs"]
mod recompute_d02_content;

#[path = "../recompute_d16_positions.rs"]
mod recompute_d16_positions;

#[path = "../retry_m2.rs"]
mod retry_m2;

#[path = "../robots_step_m2.rs"]
mod robots_step_m2;

#[path = "../serp_seed_overview.rs"]
mod serp_seed_overview;

#[path = "../zielschutz_fortsetzen.rs"]
mod zielschutz_fortsetzen;

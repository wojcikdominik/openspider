//! Sammelprogramm der Integrationstests, geschrieben von scripts/ci/testbuendel.py --write.
//! `pub mod`: Wie als eigenes Programm gelten öffentliche Hilfen einer Datei nicht als ungenutzt.
#![allow(clippy::duplicate_mod)] // Hilfsdateien gehören zu mehreren Testdateien

#[path = "../../../../tests/buendel/waechter.rs"]
mod buendel_waechter;

#[path = "../abweisungszaehler.rs"]
pub mod abweisungszaehler;

#[path = "../acceptance_s1a_redirect_crawl.rs"]
pub mod acceptance_s1a_redirect_crawl;

#[path = "../acceptance_s4a_pattern_cap.rs"]
pub mod acceptance_s4a_pattern_cap;

#[path = "../acceptance_s4b_fallen.rs"]
pub mod acceptance_s4b_fallen;

#[path = "../acceptance_s4b_pause.rs"]
pub mod acceptance_s4b_pause;

#[path = "../acceptance_s5a_recrawl.rs"]
pub mod acceptance_s5a_recrawl;

#[path = "../acceptance_s5a_support.rs"]
pub mod acceptance_s5a_support;

#[path = "../active_owner_engine.rs"]
pub mod active_owner_engine;

#[path = "../add_urls_m2.rs"]
pub mod add_urls_m2;

#[path = "../ai_input_first_title.rs"]
pub mod ai_input_first_title;

#[path = "../ai_queue_inputs.rs"]
pub mod ai_queue_inputs;

#[path = "../b4_resume.rs"]
pub mod b4_resume;

#[path = "../core_canonical_targets.rs"]
pub mod core_canonical_targets;

#[path = "../core_depth.rs"]
pub mod core_depth;

#[path = "../core_m2_switches.rs"]
pub mod core_m2_switches;

#[path = "../core_scope.rs"]
pub mod core_scope;

#[path = "../core_sitemap.rs"]
pub mod core_sitemap;

#[path = "../core_stop.rs"]
pub mod core_stop;

#[path = "../crawl_151_acceptance.rs"]
pub mod crawl_151_acceptance;

#[path = "../decide_fixtures.rs"]
pub mod decide_fixtures;

#[path = "../lifecycle_rescan.rs"]
pub mod lifecycle_rescan;

#[path = "../lifecycle_sitemaps.rs"]
pub mod lifecycle_sitemaps;

#[path = "../link_positions_store.rs"]
pub mod link_positions_store;

#[path = "../n10_frontier.rs"]
pub mod n10_frontier;

#[path = "../n28_encountered.rs"]
pub mod n28_encountered;

#[path = "../pending_w1_e01.rs"]
pub mod pending_w1_e01;

#[path = "../perf_memory.rs"]
pub mod perf_memory;

#[path = "../perf_store.rs"]
pub mod perf_store;

#[path = "../read_views_out276.rs"]
pub mod read_views_out276;

#[path = "../read_views_out277.rs"]
pub mod read_views_out277;

#[path = "../recompute_d02_content.rs"]
pub mod recompute_d02_content;

#[path = "../recompute_d16_positions.rs"]
pub mod recompute_d16_positions;

#[path = "../recrawl_ai_inputs.rs"]
pub mod recrawl_ai_inputs;

#[path = "../retry_m2.rs"]
pub mod retry_m2;

#[path = "../robots_step_m2.rs"]
pub mod robots_step_m2;

#[path = "../serp_seed_overview.rs"]
pub mod serp_seed_overview;

#[path = "../zielschutz_fortsetzen.rs"]
pub mod zielschutz_fortsetzen;

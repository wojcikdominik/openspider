//! Unabhängige Abnahmetests E01: Rechenkern für semantisch ähnliche Seiten, exakte Rechnung.
//!
//! Erwartungen ausschließlich aus `docs/spec/04-custom-integrations.md` (INTEG-180 bis INTEG-184, INTEG-188), Werte aus der eigenen
//! Vergleichsrechnung in `acceptance_e01_support`.
// acceptance: independent

mod acceptance_e01_support;

use std::collections::BTreeMap;

use acceptance_e01_support::*;
use os_analyze::semantic::{
    is_low_relevance, validate_thresholds, CompiledRules, SearchOptions, SemanticAnalysis,
};
use os_model::CancelToken;
use os_store::ai::embeddings::{input_hashes, put, EmbeddingSource, NewEmbedding};

// ---- INTEG-181: Schwelle, nächster Partner, Anzahl ----

// spec: INTEG-181
// acceptance: independent
// Drei Laufschuh-Seiten mit 0,97 / 0,965 / 0,96: je zwei Partner, nächster ist der höchste Wert.
#[test]
fn running_shoe_pages_have_two_partners_and_the_highest_as_closest() {
    let site = Site::new(&ten_pages());
    let cfg = config();
    let rows = site.rows(&cfg, 12);
    assert_rows(&rows, &expected(&ten_pages(), &cfg, |_, _| true));
    assert_eq!(
        paths(&rows, is_similar),
        ["/laufschuhe-a", "/laufschuhe-b", "/laufschuhe-c"]
    );
    for (path, partner, score) in [
        ("/laufschuhe-a", "/laufschuhe-b", 0.97),
        ("/laufschuhe-b", "/laufschuhe-a", 0.97),
        ("/laufschuhe-c", "/laufschuhe-a", 0.965),
    ] {
        let row = get(&rows, path);
        assert_eq!(row.similar, Some(2));
        let closest = row.closest.as_ref().unwrap();
        assert_eq!(closest.0, partner);
        close(closest.1, score);
    }
}

// spec: INTEG-181
// acceptance: independent
// Schwelle 0,98 → Filter leer, nächster Partner bleibt sichtbar; dieselben geladenen Vektoren genügen.
#[test]
fn a_changed_threshold_only_needs_a_new_run() {
    let site = Site::new(&ten_pages());
    let mut cfg = config();
    let analysis = site.load(&cfg, &source(12));
    assert_eq!(paths(&run(&analysis, &cfg), is_similar).len(), 3);
    cfg.embeddings.similarity_threshold = 0.98;
    let rows = run(&analysis, &cfg);
    assert!(paths(&rows, is_similar).is_empty());
    assert_rows(&rows, &expected(&ten_pages(), &cfg, |_, _| true));
    cfg.embeddings.similarity_threshold = 0.9675;
    let rows = run(&analysis, &cfg);
    assert_eq!(paths(&rows, is_similar), ["/laufschuhe-a", "/laufschuhe-b"]);
}

/// Zahl der Partner beider Seiten eines Paars mit genau diesem Kosinus.
fn pair_counts(cosine: f64, threshold: f64, dimensions: usize, seed: u64) -> [u32; 2] {
    let mut random = Random(seed);
    let first = random.direction(dimensions);
    let second = random.at_cosine(&first, cosine);
    let site = Site::new(&[
        ("/a".into(), f32s(&first)),
        ("/b".into(), scaled(&second, 0.3 + 5.0 * random.uniform())),
    ]);
    let mut cfg = config();
    cfg.embeddings.similarity_threshold = threshold;
    let rows = site.rows(&cfg, dimensions);
    for (row, partner) in rows.iter().zip(["/b", "/a"]) {
        let closest = row.closest.as_ref().unwrap();
        assert_eq!(closest.0, partner);
        close(closest.1, cosine);
    }
    [rows[0].similar.unwrap(), rows[1].similar.unwrap()]
}

// spec: INTEG-181
// acceptance: independent
// „≥“: genau 0,9500 zählt bei 0,95, 0,9499 nicht; dazu knapp darunter und darüber und die Grenzen des Bereichs.
#[test]
fn a_pair_exactly_on_the_threshold_counts_and_just_below_does_not() {
    for dimensions in [2, 3, 256, 768, 1536] {
        for threshold in [0.95, 0.5, 0.75, 1.0] {
            for seed in 0..4 {
                let counts = |cosine: f64| pair_counts(cosine, threshold, dimensions, seed);
                let place = format!("{dimensions} Dimensionen, Schwelle {threshold}, Seed {seed}");
                assert_eq!(counts(threshold), [1, 1], "genau auf der Schwelle: {place}");
                assert_eq!(counts(threshold - 1e-4), [0, 0], "0,0001 darunter: {place}");
                assert_eq!(counts(threshold - 2e-6), [0, 0], "knapp darunter: {place}");
                if threshold < 1.0 {
                    assert_eq!(counts(threshold + 2e-6), [1, 1], "knapp darüber: {place}");
                }
            }
        }
    }
}

// spec: INTEG-181
// acceptance: independent
// Identische Vektoren → 1.000; auch bei Schwelle 1,00 ein Treffer. Die Länge der Vektoren ist egal, nie mehr als 1.
#[test]
fn identical_directions_score_one() {
    let mut random = Random(7);
    for dimensions in [1, 3, 31, 768] {
        let v = random.direction(dimensions);
        let site = Site::new(&[
            ("/a".into(), f32s(&v)),
            ("/b".into(), f32s(&v)),
            ("/c".into(), scaled(&v, 1000.0)),
        ]);
        let mut cfg = config();
        cfg.embeddings.similarity_threshold = 1.0;
        for row in site.rows(&cfg, dimensions) {
            assert_eq!(row.similar, Some(2), "{} bei {dimensions}", row.path);
            let score = row.closest.unwrap().1;
            assert!(score <= 1.0);
            close(score, 1.0);
        }
        let analysis = site.load(&cfg, &source(dimensions));
        let of_a = partners(&analysis, &cfg, &site.file, "/a");
        let b = of_a.iter().find(|p| p.0 == "/b").unwrap();
        assert_eq!(b.1, 1.0, "bitgleiche Vektoren");
    }
}

// spec: INTEG-181
// acceptance: independent
// Gleichstand: lexikografisch kleinste Adresse, unabhängig von Kennung und Reihenfolge der Speicherung.
#[test]
fn ties_choose_the_smallest_address() {
    let same: &[f32] = &[0.96, 0.28, 0.0];
    let mirrored: &[f32] = &[0.96, 0.0, 0.28];
    let site = Site::new(&pages(&[
        ("/z", &[1.0, 0.0, 0.0]),
        ("/m/b", same),
        ("/m/B", mirrored),
        ("/m/a/x", mirrored),
        ("/m/a", same),
        ("/m/a-1", same),
        ("/m/a10", mirrored),
        ("/m/a9", same),
    ]));
    let cfg = config();
    let rows = site.rows(&cfg, 3);
    let closest = get(&rows, "/z").closest.clone().unwrap();
    // Bytevergleich: Großbuchstaben stehen vor Kleinbuchstaben.
    assert_eq!(closest.0, "/m/B");
    close(closest.1, 0.96);
    // Unter den gleichen Vektoren gewinnt ebenfalls die kleinste andere Adresse.
    assert_eq!(get(&rows, "/m/a").closest.as_ref().unwrap().0, "/m/a-1");
    assert_eq!(get(&rows, "/m/b").closest.as_ref().unwrap().0, "/m/a");
    // INTEG-183: Liste absteigend nach Wert; Gleiche in fester Reihenfolge.
    let analysis = site.load(&cfg, &source(3));
    let list = partners(&analysis, &cfg, &site.file, "/z");
    let names: Vec<_> = list.iter().map(|p| p.0.as_str()).collect();
    assert_eq!(
        names,
        ["/m/B", "/m/a", "/m/a-1", "/m/a/x", "/m/a10", "/m/a9", "/m/b"]
    );
}

// spec: INTEG-181
// acceptance: independent
// Rechnerisch gleiche Werte, deren Summanden nur in anderer Reihenfolge stehen, sind ein Gleichstand: Die Reihenfolge der
// Addition darf die Wahl nicht bestimmen.
#[test]
fn permuted_vectors_tie_despite_floating_point_order() {
    let mut random = Random(181);
    for dimensions in [5, 24, 100] {
        let mut values: Vec<f32> = f32s(&random.direction(dimensions));
        let mut list = vec![("/quelle".to_string(), vec![1.0_f32; dimensions])];
        for i in 0..40 {
            random.shuffle(&mut values);
            list.push((format!("/ziel-{i:02}"), values.clone()));
        }
        // Damit jedes Ziel seinen Wert zur Quelle behält, aber nur die Quelle geprüft wird.
        random.shuffle(&mut list);
        let site = Site::new(&list);
        let mut cfg = config();
        cfg.embeddings.pair_rules = vec![pair("/quelle$", "/ziel-")];
        let rows = site.rows(&cfg, dimensions);
        let closest = get(&rows, "/quelle").closest.clone().unwrap();
        assert_eq!(
            closest.0, "/ziel-00",
            "{dimensions} Dimensionen, Wert {}",
            closest.1
        );
    }
}

// spec: INTEG-181
// acceptance: independent
// Ein echter Vorsprung von 0,00001 ist kein Gleichstand: Der höhere Wert gewinnt trotz größerer Adresse.
#[test]
fn a_small_lead_beats_the_smaller_address() {
    let mut random = Random(3);
    let first = random.direction(768);
    let lower = random.at_cosine(&first, 0.90000);
    let higher = random.at_cosine(&first, 0.90001);
    let site = Site::new(&[
        ("/quelle".into(), f32s(&first)),
        ("/a".into(), f32s(&lower)),
        ("/z".into(), f32s(&higher)),
    ]);
    let rows = site.rows(&config(), 768);
    let closest = get(&rows, "/quelle").closest.clone().unwrap();
    assert_eq!(closest.0, "/z");
    close(closest.1, 0.90001);
    assert_eq!(get(&rows, "/quelle").similar, Some(0));
}

// spec: INTEG-181
// acceptance: independent
// Zufällige Mengen gegen die eigene paarweise Rechnung, mehrere Schwellen und Dimensionen, Vektoren verschiedener Länge.
#[test]
fn random_sites_match_the_pairwise_reference() {
    for (seed, count, dimensions, threshold) in [
        (1, 2, 4, 0.5),
        (2, 60, 7, 0.95),
        (3, 150, 32, 0.8),
        (4, 257, 33, 0.65),
        (5, 90, 768, 0.95),
    ] {
        let mut data = clustered(count, dimensions, count / 10, seed).pages;
        let mut random = Random(seed + 100);
        for (_, v) in &mut data {
            let factor = (0.01 + 50.0 * random.uniform()) as f32;
            for x in v {
                *x *= factor;
            }
        }
        let site = Site::new(&data);
        let mut cfg = config();
        cfg.embeddings.similarity_threshold = threshold;
        let rows = site.rows(&cfg, dimensions);
        assert_rows(&rows, &expected(&data, &cfg, |_, _| true));
    }
}

// spec: INTEG-181
// acceptance: independent
// Nie mit sich selbst; eine einzelne Seite hat keinen zulässigen Partner → leere Zellen und Anzahl 0.
#[test]
fn a_single_page_has_no_partner() {
    let site = Site::new(&pages(&[("/", &[0.6, 0.8])]));
    let rows = site.rows(&config(), 2);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].closest, None);
    assert_eq!(rows[0].similar, Some(0));
    close(rows[0].relevance.unwrap(), 1.0);
}

// spec: INTEG-181
// acceptance: independent
// Adressen, die sich nur im Fragment unterscheiden, gelten als dieselbe URL und sind keine Partner.
#[test]
fn addresses_differing_only_in_the_fragment_are_the_same_url() {
    let v: &[f32] = &[1.0, 0.0];
    let site = Site::new(&pages(&[
        ("/seite#oben", v),
        ("/seite#unten", v),
        ("/seite", v),
        ("/seite2", &[0.9, 0.1]),
    ]));
    let cfg = config();
    assert!(!cfg.advanced.crawl_fragments);
    let rows = site.rows(&cfg, 2);
    for path in ["/seite", "/seite#oben", "/seite#unten"] {
        let row = get(&rows, path);
        assert_eq!(row.closest.as_ref().unwrap().0, "/seite2", "{path}");
        assert_eq!(row.similar, Some(1), "{path}");
    }
    let analysis = site.load(&cfg, &source(2));
    assert_eq!(partners(&analysis, &cfg, &site.file, "/seite").len(), 1);
}

// spec: INTEG-181
// acceptance: independent
// Nachtrag 22.12.2026, Punkt 1: Seiten A, B#x und B#y mit gleichen Vektoren → A hat einen Partner, genannt wird die kleinere
// Adresse. Gilt auch für die Detailansicht und die Näherung.
#[test]
fn fragment_variants_count_as_one_partner_of_a_third_page() {
    let v: &[f32] = &[0.6, 0.8];
    let site = Site::new(&pages(&[("/b#y", v), ("/a", v), ("/b#x", v)]));
    let cfg = config();
    assert!(!cfg.advanced.crawl_fragments);
    for exact_limit in [100_000, 0] {
        let options = SearchOptions {
            exact_limit,
            ..SearchOptions::default()
        };
        let analysis = site.load_with(&cfg, &source(2), options);
        let rows = run(&analysis, &cfg);
        let a = get(&rows, "/a");
        assert_eq!(a.closest.as_ref().unwrap().0, "/b#x");
        assert_eq!(a.similar, Some(1), "exakt bis {exact_limit}");
        let list = partners(&analysis, &cfg, &site.file, "/a");
        let names: Vec<_> = list.iter().map(|p| p.0.as_str()).collect();
        assert_eq!(names, ["/b#x"]);
        for path in ["/b#x", "/b#y"] {
            assert_eq!(get(&rows, path).closest.as_ref().unwrap().0, "/a");
            assert_eq!(get(&rows, path).similar, Some(1));
        }
    }
}

// spec: INTEG-181
// acceptance: independent
// Nachtrag 22.12.2026, Punkte 2 und 4: Werte, die höchstens 2,5e-7 auseinanderliegen, sind ein Gleichstand (kleinste Adresse
// gewinnt, Liste nach Adresse); ein Vorsprung von 1e-6 ist keiner.
#[test]
fn values_within_the_rounding_margin_are_a_tie() {
    for (lead, first) in [(1e-7, "/a"), (1e-6, "/z")] {
        let vector = |cosine: f64| f32s(&[cosine, (1.0 - cosine * cosine).sqrt()]);
        let site = Site::new(&[
            ("/quelle".into(), vec![1.0, 0.0]),
            ("/a".into(), vector(0.97)),
            ("/z".into(), vector(0.97 + lead)),
        ]);
        let cfg = config();
        let analysis = site.load(&cfg, &source(2));
        let rows = run(&analysis, &cfg);
        let closest = get(&rows, "/quelle").closest.clone().unwrap();
        assert_eq!(closest.0, first, "Vorsprung {lead}");
        let list = partners(&analysis, &cfg, &site.file, "/quelle");
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].0, first, "Vorsprung {lead}");
    }
}

// spec: INTEG-181
// acceptance: independent
// Nachtrag 22.12.2026, Punkt 2: 1e-7 unter der Schwelle liegt im Rechenspielraum, für beide Schwellen.
#[test]
fn values_within_the_rounding_margin_reach_the_threshold() {
    assert_eq!(pair_counts(0.95 - 1e-7, 0.95, 2, 1), [1, 1]);
    assert!(!is_low_relevance(0.4 - 1e-7, 0.4));
    assert!(is_low_relevance(0.4 - 1e-6, 0.4));
}

// spec: INTEG-181
// acceptance: independent
// 0,50 bis 1,00 (Ähnlichkeit) und 0 bis 1 (Low Relevance); alles andere wird abgelehnt, auch NaN.
#[test]
fn thresholds_outside_the_range_are_rejected() {
    let site = Site::new(&ten_pages());
    let base = config();
    let analysis = site.load(&base, &source(12));
    let check = |similarity: f64, relevance: f64| {
        let mut e = base.embeddings.clone();
        e.similarity_threshold = similarity;
        e.low_relevance_threshold = relevance;
        let valid = validate_thresholds(&e).is_ok();
        assert_eq!(analysis.run(&e, &CancelToken::new()).is_ok(), valid);
        valid
    };
    for (similarity, relevance) in [(0.5, 0.4), (1.0, 0.4), (0.95, 0.0), (0.95, 1.0)] {
        assert!(check(similarity, relevance), "{similarity} / {relevance}");
    }
    for bad in [0.499_999, 1.000_001, 0.0, -0.95, f64::NAN, f64::INFINITY] {
        assert!(!check(bad, 0.4), "Ähnlichkeit {bad}");
    }
    for bad in [-0.000_001, 1.000_001, f64::NAN, f64::NEG_INFINITY] {
        assert!(!check(0.95, bad), "Low Relevance {bad}");
    }
}

// ---- INTEG-182: Schwerpunkt und Low Relevance ----

// spec: INTEG-182
// acceptance: independent
// Nur die Steuerrecht-Seite liegt unter 0,4; fünf nahezu gleiche und ein orthogonaler Vektor → nur der orthogonale.
#[test]
fn the_off_topic_page_is_the_only_low_relevance_page() {
    let rows = Site::new(&ten_pages()).rows(&config(), 12);
    assert_eq!(paths(&rows, |r| r.low), ["/steuerrecht"]);

    let near: Vec<(String, Vec<f32>)> = (0..5)
        .map(|i| (format!("/nah-{i}"), vec![1.0, 0.001 * i as f32, 0.0]))
        .chain([("/orthogonal".to_string(), vec![0.0, 0.0, 1.0])])
        .collect();
    let cfg = config();
    let rows = Site::new(&near).rows(&cfg, 3);
    assert_eq!(paths(&rows, |r| r.low), ["/orthogonal"]);
    let units: Vec<_> = near.iter().map(|p| unit(&p.1)).collect();
    for (row, score) in rows.iter().zip(expected_relevance(&units)) {
        let actual = row.relevance.unwrap();
        assert!((-1.0..=1.0).contains(&actual));
        close(actual, score);
    }
}

// spec: INTEG-182
// acceptance: independent
// Zwei gespiegelte Vektoren haben denselben, bekannten Kosinus zum Schwerpunkt: genau auf der Schwelle gilt als relevant.
#[test]
fn a_relevance_score_exactly_on_the_threshold_is_relevant() {
    for dimensions in [2, 768] {
        for threshold in [0.4, 0.25, 0.7] {
            for (offset, low) in [(0.0, false), (-2e-6, true), (2e-6, false), (-1e-4, true)] {
                let cosine: f64 = threshold + offset;
                let mut random = Random(182);
                let axis = random.direction(dimensions);
                let one = random.at_cosine(&axis, cosine);
                let other: Vec<f64> = axis
                    .iter()
                    .zip(&one)
                    .map(|(a, x)| 2.0 * cosine * a - x)
                    .collect();
                let site = Site::new(&[
                    ("/eins".into(), scaled(&one, 1.0)),
                    ("/zwei".into(), scaled(&other, 1.0)),
                ]);
                let mut cfg = config();
                cfg.embeddings.low_relevance_threshold = threshold;
                for row in site.rows(&cfg, dimensions) {
                    close(row.relevance.unwrap(), cosine);
                    assert_eq!(row.low, low, "{cosine} gegen {threshold}, {dimensions}");
                }
            }
        }
    }
    assert!(!is_low_relevance(0.4, 0.4));
    assert!(is_low_relevance(0.3999, 0.4));
    assert!(!is_low_relevance(0.4001, 0.4));
}

// spec: INTEG-182
// acceptance: independent
// Erst normalisieren, dann mitteln: Lange Vektoren ziehen den Schwerpunkt nicht zu sich. Werte bis −1.
#[test]
fn the_centroid_uses_normalized_vectors_and_scores_reach_minus_one() {
    let data = pages(&[
        ("/a", &[1.0, 0.0]),
        ("/b", &[2.0, 0.0]),
        ("/c", &[0.5, 0.0]),
        ("/gegen", &[-1000.0, 0.0]),
    ]);
    let mut cfg = config();
    cfg.embeddings.low_relevance_threshold = 0.0;
    let rows = Site::new(&data).rows(&cfg, 2);
    for path in ["/a", "/b", "/c"] {
        close(get(&rows, path).relevance.unwrap(), 1.0);
        assert!(!get(&rows, path).low);
    }
    close(get(&rows, "/gegen").relevance.unwrap(), -1.0);
    assert!(get(&rows, "/gegen").low);
}

// spec: INTEG-182
// acceptance: independent
// Heben sich alle Vektoren auf, bleibt der Relevanzwert leer und keine Seite ist „Low Relevance“ (INTEG-181, Nachtrag
// 22.12.2026, Punkt 5). Eine negative Ähnlichkeit wird so gezeigt, nicht auf 0 angehoben (Punkt 3).
#[test]
fn a_centroid_without_direction_yields_no_score() {
    let data = pages(&[("/a", &[1.0, 0.0]), ("/b", &[-1.0, 0.0])]);
    for row in Site::new(&data).rows(&config(), 2) {
        assert_eq!((row.relevance, row.low), (None, false));
        assert_eq!(row.similar, Some(0));
        close(row.closest.unwrap().1, -1.0);
    }
}

// ---- INTEG-180: URLs ohne brauchbaren Vektor, Teilfunktionen ----

// spec: INTEG-180
// acceptance: independent
// Eine URL ohne Vektor ist weder Quelle noch Ziel, hat keinen Relevanzwert, und der Schwerpunkt bleibt bitgleich.
#[test]
fn a_url_without_a_vector_changes_nothing_for_the_others() {
    let cfg = config();
    let site = Site::new(&ten_pages());
    let before = site.rows(&cfg, 12);
    site.page(500, "/ohne-vektor");
    site.page(501, "/aaa-ohne-vektor");
    assert_eq!(site.rows(&cfg, 12), before);
}

// spec: INTEG-180
// acceptance: independent
// Nullvektor, NaN, unendliche Werte in der Datei (z. B. fremd geschrieben oder beschädigt): wie „ohne Vektor“, der Rest wird
// unverändert gerechnet.
#[test]
fn unusable_vectors_in_the_file_count_as_missing() {
    let cfg = config();
    let site = Site::new(&ten_pages());
    let before = site.rows(&cfg, 12);
    let with = |value: f32| {
        let mut v = vec![0.5_f32; 12];
        v[11] = value;
        v
    };
    for (id, vector) in (600..).zip([
        vec![0.0_f32; 12],
        vec![-0.0; 12],
        with(f32::NAN),
        with(-f32::NAN),
        with(f32::INFINITY),
        with(f32::NEG_INFINITY),
    ]) {
        site.page(id, &format!("/kaputt-{id}"));
        let bytes: Vec<u8> = vector.iter().flat_map(|x| x.to_le_bytes()).collect();
        site.file
            .conn()
            .execute(
                "INSERT INTO ai_embeddings (url_id, prompt_id, prompt_version, provider, model, dimensions, input_hash, vector) \
                 VALUES (?1, 'system:page-embedding', '1', 'openai', 'text-embedding-3-small', 12, 'hash', ?2)",
                rusqlite::params![id, bytes],
            )
            .unwrap();
    }
    assert_eq!(site.rows(&cfg, 12), before);
}

// spec: INTEG-181
// acceptance: independent
// Endliche, aber extreme Beträge: Der Kosinus hängt nur von der Richtung ab (kein Über- oder Unterlauf).
#[test]
fn extreme_magnitudes_keep_their_direction() {
    let site = Site::new(&pages(&[
        ("/gross", &[3e38, 3e38, 0.0]),
        ("/klein", &[1e-38, 1e-38, 0.0]),
        ("/normal", &[1.0, 0.0, 0.0]),
    ]));
    let rows = site.rows(&config(), 3);
    let gross = get(&rows, "/gross");
    assert_eq!(gross.similar, Some(1));
    assert_eq!(gross.closest.as_ref().unwrap().0, "/klein");
    close(gross.closest.as_ref().unwrap().1, 1.0);
    let normal = get(&rows, "/normal").closest.clone().unwrap();
    close(normal.1, std::f64::consts::FRAC_1_SQRT_2);
}

// spec: INTEG-180
// acceptance: independent
// „Semantische Ähnlichkeit“ und „Low Relevance“ werden einzeln aktiviert; die andere Spalte bleibt leer.
#[test]
fn both_parts_are_switched_separately() {
    let site = Site::new(&ten_pages());
    let mut cfg = config();
    let full = site.rows(&cfg, 12);
    cfg.embeddings.low_relevance_enabled = false;
    for (row, full) in site.rows(&cfg, 12).iter().zip(&full) {
        assert_eq!((&row.closest, row.similar), (&full.closest, full.similar));
        assert_eq!((row.relevance, row.low), (None, false));
    }
    cfg.embeddings.low_relevance_enabled = true;
    cfg.embeddings.similarity_enabled = false;
    for (row, full) in site.rows(&cfg, 12).iter().zip(&full) {
        assert_eq!((row.relevance, row.low), (full.relevance, full.low));
        assert_eq!((&row.closest, row.similar), (&None, None));
    }
}

// spec: INTEG-180
// acceptance: independent
// Der Hash des gesendeten Texts entscheidet, ob ein Vektor noch gilt: Nach einer Textänderung zählt der alte Vektor nicht mehr,
// nach dem Ersetzen wieder.
#[test]
fn a_vector_of_a_changed_text_is_not_used() {
    let cfg = config();
    let data = ten_pages();
    let site = Site::new(&data);
    let set = source(12);
    let mut inputs: BTreeMap<i64, String> = input_hashes(site.file.conn(), &set).unwrap();
    assert_eq!(inputs.len(), 10);
    let rows = |inputs: &BTreeMap<i64, String>| {
        let analysis = SemanticAnalysis::load(
            &site.file,
            &cfg,
            &set,
            Some(inputs),
            SearchOptions::default(),
            &CancelToken::new(),
        )
        .unwrap();
        run(&analysis, &cfg)
    };
    assert_rows(&rows(&inputs), &expected(&data, &cfg, |_, _| true));

    // `/laufschuhe-b` (Kennung 2) hat neuen Text.
    inputs.insert(2, "neuer-hash".into());
    let without: Vec<_> = data
        .iter()
        .filter(|p| p.0 != "/laufschuhe-b")
        .cloned()
        .collect();
    assert_rows(&rows(&inputs), &expected(&without, &cfg, |_, _| true));

    // Neuer Vektor zum neuen Text ersetzt den alten.
    let mut fresh = data.clone();
    fresh[1].1 = vec![0.3; 12];
    let row = NewEmbedding {
        url_id: 2,
        input_hash: "neuer-hash",
        vector: &fresh[1].1,
    };
    put(site.file.conn(), &set, &[row]).unwrap();
    assert_rows(&rows(&inputs), &expected(&fresh, &cfg, |_, _| true));
}

// ---- INTEG-183: Detailansicht ----

// spec: INTEG-183
// acceptance: independent
// Partner ab der Schwelle, absteigend; Zeilenzahl = `No. Semantically Similar`; jedes Paar steht in beiden Richtungen.
#[test]
fn the_detail_list_matches_the_count_and_is_sorted() {
    let data = clustered(200, 24, 25, 183).pages;
    let site = Site::new(&data);
    let mut cfg = config();
    cfg.embeddings.similarity_threshold = 0.6;
    let analysis = site.load(&cfg, &source(24));
    let rows = run(&analysis, &cfg);
    let units: BTreeMap<&str, Vec<f64>> = data.iter().map(|(p, v)| (p.as_str(), unit(v))).collect();
    let mut found = 0;
    for row in &rows {
        let list = partners(&analysis, &cfg, &site.file, &row.path);
        assert_eq!(list.len(), row.similar.unwrap() as usize, "{}", row.path);
        let mut wanted: Vec<(&str, f64)> = units
            .iter()
            .filter(|(p, _)| **p != row.path)
            .map(|(p, u)| (*p, dot(u, &units[row.path.as_str()])))
            .filter(|(_, s)| *s >= 0.6)
            .collect();
        wanted.sort_by(|a, b| b.1.total_cmp(&a.1));
        let mut names: Vec<&str> = list.iter().map(|p| p.0.as_str()).collect();
        let mut wanted_names: Vec<&str> = wanted.iter().map(|p| p.0).collect();
        assert!(
            list.windows(2).all(|w| w[0].1 >= w[1].1 - 2.5e-7),
            "{}",
            row.path
        );
        for ((_, score), (_, wanted)) in list.iter().zip(&wanted) {
            close(*score, *wanted);
        }
        if let Some(first) = list.first() {
            assert_eq!(Some(first), row.closest.as_ref());
        }
        names.sort_unstable();
        wanted_names.sort_unstable();
        assert_eq!(names, wanted_names, "{}", row.path);
        found += list.len();
    }
    assert!(found >= 50 && found % 2 == 0, "{found} gerichtete Paare");
}

// spec: INTEG-183
// acceptance: independent
#[test]
fn the_detail_list_of_the_shoe_page_is_descending() {
    let site = Site::new(&ten_pages());
    let cfg = config();
    let analysis = site.load(&cfg, &source(12));
    let list = partners(&analysis, &cfg, &site.file, "/laufschuhe-c");
    let names: Vec<_> = list.iter().map(|p| p.0.as_str()).collect();
    assert_eq!(names, ["/laufschuhe-a", "/laufschuhe-b"]);
    close(list[0].1, 0.965);
    close(list[1].1, 0.96);
    assert!(partners(&analysis, &cfg, &site.file, "/steuerrecht").is_empty());
}

// ---- INTEG-184: Regeln ----

/// Je Bereich mehrere Seiten; alle Vektoren sehr ähnlich, aber verschieden.
fn rule_pages() -> Vec<(String, Vec<f32>)> {
    let mut random = Random(184);
    let center = random.direction(16);
    [
        "/blog/a",
        "/blog/b",
        "/blog/tag/x",
        "/shop/a",
        "/shop/b",
        "/tag/a",
        "/tag/b",
        "/alt/x",
        "/alt/y",
        "/neu/x",
        "/neu/y",
        "/impressum",
    ]
    .iter()
    .map(|p| {
        let cosine = 0.98 + 0.019 * random.uniform();
        ((*p).to_string(), f32s(&random.at_cosine(&center, cosine)))
    })
    .collect()
}

fn only(keep: impl Fn(&str) -> bool) -> Vec<(String, Vec<f32>)> {
    rule_pages().into_iter().filter(|p| keep(&p.0)).collect()
}

// spec: INTEG-184
// acceptance: independent
// Ausschluss `/tag/`: keine Werte, kein Filter, kein Beitrag zum Schwerpunkt. Der Ausschluss hat Vorrang vor dem Einschluss.
#[test]
fn include_and_exclude_rules_define_the_set() {
    let site = Site::new(&rule_pages());
    let mut cfg = config();
    let check = |cfg: &os_model::CrawlConfig, keep: &dyn Fn(&str) -> bool| {
        assert_rows(
            &site.rows(cfg, 16),
            &expected(&only(keep), cfg, |_, _| true),
        );
    };
    cfg.embeddings.rules = vec![exclude("/tag/")];
    check(&cfg, &|p| !p.contains("/tag/"));
    cfg.embeddings.rules = vec![include("/blog/")];
    check(&cfg, &|p| p.starts_with("/blog/"));
    // Vorrang unabhängig von der Reihenfolge der Regeln.
    for rules in [
        vec![include("/blog/"), exclude("/blog/tag/")],
        vec![exclude("/blog/tag/"), include("/blog/")],
    ] {
        cfg.embeddings.rules = rules;
        check(&cfg, &|p| p == "/blog/a" || p == "/blog/b");
    }
    // Mehrere Einschlussregeln wirken als Oder; ohne die Option zählt jedes Paar.
    cfg.embeddings.rules = vec![include("/blog/"), include("/shop/")];
    check(&cfg, &|p| {
        p.starts_with("/blog/") || p.starts_with("/shop/")
    });
    cfg.embeddings.rules = vec![include("/gibt-es-nicht/")];
    assert!(site.rows(&cfg, 16).is_empty());
}

// spec: INTEG-184
// acceptance: independent
// „nur innerhalb gleicher Regel vergleichen“: Blog nie mit Shop; wer zwei Regeln erfüllt, darf mit beiden Gruppen.
#[test]
fn compare_within_rule_needs_a_shared_include_rule() {
    let site = Site::new(&rule_pages());
    let mut cfg = config();
    cfg.embeddings.compare_within_rule = true;
    cfg.embeddings.rules = vec![
        include("/blog/"),
        include("/shop/"),
        include("/shop/a$|/alt/"),
    ];
    let groups = |p: &str| {
        [
            p.starts_with("/blog/"),
            p.starts_with("/shop/"),
            p == "/shop/a" || p.starts_with("/alt/"),
        ]
    };
    let set = only(|p| groups(p).contains(&true));
    let wanted = expected(&set, &cfg, |a, b| {
        groups(a).iter().zip(groups(b)).any(|(x, y)| *x && y)
    });
    let rows = site.rows(&cfg, 16);
    assert_rows(&rows, &wanted);
    assert_eq!(get(&rows, "/blog/a").similar, Some(2));
    assert_eq!(get(&rows, "/shop/a").similar, Some(3));
    assert_eq!(get(&rows, "/shop/b").similar, Some(1));
    // Der Schwerpunkt entsteht aus der ganzen Vergleichsmenge, nicht je Regel.
    cfg.embeddings.compare_within_rule = false;
    for (with, without) in rows.iter().zip(site.rows(&cfg, 16)) {
        assert_eq!(with.relevance, without.relevance);
    }
}

// spec: INTEG-184
// acceptance: independent
// Paarregel alt → neu ist gerichtet; Relevanzwerte bleiben bitgleich. Quelle und Ziel müssen dieselbe Regel erfüllen.
#[test]
fn pair_rules_are_directed_and_leave_the_relevance_alone() {
    let site = Site::new(&rule_pages());
    let mut cfg = config();
    let plain = site.rows(&cfg, 16);
    cfg.embeddings.pair_rules = vec![pair("^.*/alt/", "^.*/neu/")];
    let alt_neu = |a: &str, b: &str| a.starts_with("/alt/") && b.starts_with("/neu/");
    let rows = site.rows(&cfg, 16);
    assert_rows(&rows, &expected(&rule_pages(), &cfg, alt_neu));
    for (row, plain) in rows.iter().zip(&plain) {
        assert_eq!((row.relevance, row.low), (plain.relevance, plain.low));
    }
    let target = get(&rows, "/neu/y");
    assert_eq!((&target.closest, target.similar), (&None, Some(0)));
    let analysis = site.load(&cfg, &source(16));
    assert_eq!(partners(&analysis, &cfg, &site.file, "/alt/x").len(), 2);
    assert!(partners(&analysis, &cfg, &site.file, "/neu/y").is_empty());

    cfg.embeddings.pair_rules.push(pair("/blog/", "/shop/"));
    let both =
        |a: &str, b: &str| alt_neu(a, b) || (a.starts_with("/blog/") && b.starts_with("/shop/"));
    assert_rows(&site.rows(&cfg, 16), &expected(&rule_pages(), &cfg, both));
}

// spec: INTEG-184
// acceptance: independent
// Alle Bedingungen zusammen: Vergleichsmenge und Paarregel und gemeinsame Einschlussregel.
#[test]
fn all_rule_kinds_apply_together() {
    let site = Site::new(&rule_pages());
    let mut cfg = config();
    cfg.embeddings.rules = vec![
        include("/(alt|neu)/x$"),
        include("/(alt|neu)/"),
        include("/shop/"),
        exclude("/neu/y$"),
    ];
    cfg.embeddings.compare_within_rule = true;
    cfg.embeddings.pair_rules = vec![pair("/alt/", "/neu/|/shop/"), pair("/shop/", "/shop/")];
    let set = only(|p| {
        p != "/neu/y"
            && ["/alt/", "/neu/", "/shop/"]
                .iter()
                .any(|s| p.starts_with(s))
    });
    let wanted = expected(&set, &cfg, |a, b| {
        (a.starts_with("/alt/") && b == "/neu/x")
            || (a.starts_with("/shop/") && b.starts_with("/shop/"))
    });
    assert_rows(&site.rows(&cfg, 16), &wanted);
}

// spec: INTEG-184
// acceptance: independent
// `noindex` bleibt mit Standardeinstellung draußen (auch aus dem Schwerpunkt); ohne die Option gehört die Seite dazu.
#[test]
fn non_indexable_pages_only_join_when_the_option_is_off() {
    let data = rule_pages();
    let site = Site::empty();
    for (id, (path, vector)) in (1..).zip(&data) {
        let indexability = if path == "/blog/b" || path == "/neu/x" {
            "Non-Indexable"
        } else {
            "Indexable"
        };
        site.page_with(id, path, indexability);
        site.vectors(&source(16), &[(id, vector)]);
    }
    let mut cfg = config();
    assert!(cfg.embeddings.only_indexable, "Standard an");
    assert_rows(
        &site.rows(&cfg, 16),
        &expected(&only(|p| p != "/blog/b" && p != "/neu/x"), &cfg, |_, _| {
            true
        }),
    );
    cfg.embeddings.only_indexable = false;
    assert_rows(&site.rows(&cfg, 16), &expected(&data, &cfg, |_, _| true));
}

// spec: INTEG-184
// acceptance: independent
// Ungültige Muster werden abgelehnt, mit Hinweis auf die Stelle.
#[test]
fn invalid_patterns_are_rejected_with_their_key() {
    let mut cfg = config().embeddings;
    assert!(CompiledRules::compile(&cfg).is_ok());
    cfg.rules = vec![include("/ok/"), exclude("(")];
    let message = CompiledRules::compile(&cfg).unwrap_err().to_string();
    assert!(message.contains("embeddings.rules"), "{message}");
    cfg.rules.clear();
    for bad in [pair("[", "/neu/"), pair("/alt/", "*")] {
        cfg.pair_rules = vec![bad];
        let message = CompiledRules::compile(&cfg).unwrap_err().to_string();
        assert!(message.contains("embeddings.pair_rules"), "{message}");
    }
}

// ---- INTEG-188: mehrere Sätze ----

fn other_set(prompt: &str, provider: &str, model: &str, dimensions: usize) -> EmbeddingSource {
    EmbeddingSource {
        prompt_id: prompt.into(),
        prompt_version: "1".into(),
        provider: provider.into(),
        model: model.into(),
        dimensions: dimensions as u32,
    }
}

// spec: INTEG-188
// acceptance: independent
// Zwei Sätze mit verschiedenen Vektoren und Dimensionen: Der Wechsel zeigt die Werte des jeweils anderen, hin und zurück.
#[test]
fn switching_the_set_shows_the_scores_of_the_other_model() {
    let cfg = config();
    let first = ten_pages();
    let site = Site::new(&first);
    let mut random = Random(188);
    let second: Vec<(String, Vec<f32>)> = first
        .iter()
        .map(|(p, _)| (p.clone(), f32s(&random.direction(5))))
        .collect();
    let gemini = other_set("eigener", "gemini", "gemini-embedding-001", 5);
    for (id, (_, v)) in (1..).zip(&second) {
        site.vectors(&gemini, &[(id, v)]);
    }
    for _ in 0..2 {
        assert_rows(&site.rows(&cfg, 12), &expected(&first, &cfg, |_, _| true));
        assert_rows(
            &run(&site.load(&cfg, &gemini), &cfg),
            &expected(&second, &cfg, |_, _| true),
        );
    }
}

// spec: INTEG-188
// acceptance: independent
// Im selben Satz liegen nach einem abgebrochenen Wechsel Vektoren mehrerer Modelle, Anbieter und Dimensionen: Verglichen wird nur
// innerhalb derselben Herkunft, auch bei gleicher Dimension und gleichem Modellnamen.
#[test]
fn vectors_of_different_models_are_never_compared() {
    let cfg = config();
    let site = Site::empty();
    let prompt = "system:page-embedding";
    let sets = [
        other_set(prompt, "openai", "modell-1", 3),
        other_set(prompt, "openai", "modell-2", 3),
        other_set(prompt, "custom:test", "modell-1", 3),
        other_set(prompt, "openai", "modell-1", 4),
    ];
    let mut id = 0;
    for (s, set) in sets.iter().enumerate() {
        for i in 0..3 {
            id += 1;
            site.page(id, &format!("/satz-{s}/{i}"));
            let mut v = vec![0.0; set.dimensions as usize];
            v[0] = 1.0;
            v[1] = 0.01 * i as f32;
            site.vectors(set, &[(id, &v)]);
        }
    }
    for (s, set) in sets.iter().enumerate() {
        let rows = run(&site.load(&cfg, set), &cfg);
        assert_eq!(rows.len(), 3, "Satz {s}");
        for row in rows {
            let prefix = format!("/satz-{s}/");
            assert!(row.path.starts_with(&prefix), "{}", row.path);
            assert_eq!(row.similar, Some(2));
            assert!(row.closest.unwrap().0.starts_with(&prefix));
        }
    }
}

// spec: INTEG-180
// acceptance: independent
// Nachtrag 22.12.2026: Der mitgelieferte Prompt behält Kennung und Version, wenn das Modell wechselt. „Ein Wechsel von Modell,
// Dimension oder Endpunkt ergibt neue Vektoren“; „Wechsel zurück auf OpenAI und neue Analyse ohne Neuanforderung → Werte des
// früheren Satzes“ (auch INTEG-188: alle Sätze werden gespeichert).
#[test]
fn switching_the_model_back_shows_the_earlier_scores() {
    let cfg = config();
    let data = ten_pages();
    let site = Site::new(&data);
    let before = site.rows(&cfg, 12);
    let custom = other_set("system:page-embedding", "custom:test", "embed-only", 12);
    let mut random = Random(180);
    for id in 1..=10 {
        site.vectors(&custom, &[(id, &f32s(&random.direction(12)))]);
    }
    assert_eq!(run(&site.load(&cfg, &custom), &cfg).len(), 10);
    assert_eq!(site.rows(&cfg, 12), before);
}

// ---- Wiederholbarkeit, erneutes Öffnen ----

// spec: INTEG-181
// acceptance: independent
// Bitgleiche Werte bei wiederholtem Lauf, jeder Threadzahl, anderer Reihenfolge der Seiten (und damit anderen Kennungen).
#[test]
fn repeated_runs_give_identical_results() {
    let mut data = clustered(300, 48, 30, 99).pages;
    // Viele Gleichstände.
    for i in 0..60 {
        data[i + 100].1 = data[i % 7].1.clone();
    }
    let mut cfg = config();
    cfg.embeddings.similarity_threshold = 0.7;
    let site = Site::new(&data);
    let analysis = site.load(&cfg, &source(48));
    let first = run(&analysis, &cfg);
    assert_eq!(run(&analysis, &cfg), first);
    for threads in [1, 2, 3, 16] {
        let options = SearchOptions {
            threads,
            ..SearchOptions::default()
        };
        let rows = run(&site.load_with(&cfg, &source(48), options), &cfg);
        assert_eq!(rows, first, "{threads} Threads");
    }
    Random(5).shuffle(&mut data);
    let rows = Site::new(&data).rows(&cfg, 48);
    for (row, first) in rows.iter().zip(&first) {
        assert_eq!(row.path, first.path);
        assert_eq!(row.closest, first.closest, "{}", row.path);
        assert_eq!((row.similar, row.low), (first.similar, first.low));
        close(row.relevance.unwrap(), first.relevance.unwrap());
    }
}

// spec: INTEG-180
// acceptance: independent
// Vektoren stehen in der Crawl-Datei: Nach dem erneuten Öffnen (nur lesend) kommen bitgleiche Ergebnisse heraus.
#[test]
fn results_survive_reopening_the_file() {
    let cfg = config();
    let site = Site::new(&ten_pages());
    let before = site.rows(&cfg, 12);
    let Site {
        _dir: dir,
        path,
        file,
    } = site;
    drop(file);
    let file = reopen(&path);
    let analysis = load(&file, &cfg, &source(12), SearchOptions::default());
    assert_eq!(run(&analysis, &cfg), before);
    drop(dir);
}

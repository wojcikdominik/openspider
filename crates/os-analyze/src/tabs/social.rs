//! Tab „Social“: Open Graph, Cards und Social-Bilder (TECH-320 bis TECH-323). Ohne Paritätsbezug.
//!
//! * Grundlage sind `social_tags` (Angaben des `<head>` in Dokumentreihenfolge; je Angabe gilt die erste) und
//!   `social_images` (Prüfung je Bild-URL).
//! * **Wirksamer Wert** einer Card-Angabe: `twitter:*`, ersatzweise die Open-Graph-Angabe.
//! * **Social-Bilder** einer Seite: das erste `og:image` und, falls abweichend, das eigene `twitter:image`. Die Bildfilter
//!   prüfen beide; die Bildspalten zeigen das `og:image`, ohne `og:image` das `twitter:image`.
//! * Die empfohlene Größe gilt für `og:image` und für das eigene Bild einer `summary_large_image`-Card.

use os_model::{CrawlConfig, Value};

use crate::defs::{ColumnDef, ColumnKind, FilterDef, FilterKind, Needs, Requirement, TabDef};

/// Die Datei stammt aus einem Crawl mit Social-Erfassung (`crawl_meta.social_captured`).
const CAPTURED: &str =
    "COALESCE((SELECT m.value = '1' FROM crawl_meta m WHERE m.key = 'social_captured'), 0)";

/// Feld der ersten Angabe `$property` der Seite.
macro_rules! first {
    ($property:literal, $field:literal) => {
        concat!(
            "(SELECT ",
            $field,
            " FROM social_tags t WHERE t.page_id = u.id AND t.property = '",
            $property,
            "' ORDER BY t.position LIMIT 1)"
        )
    };
    ($property:literal) => {
        first!($property, "t.content")
    };
}

macro_rules! has {
    ($property:literal) => {
        concat!(
            "EXISTS (SELECT 1 FROM social_tags t WHERE t.page_id = u.id AND t.property = '",
            $property,
            "')"
        )
    };
}

/// Strukturangabe des ersten `og:image`: steht zwischen ihm und dem nächsten `og:image`.
macro_rules! image_attr {
    ($property:literal) => {
        concat!(
            "(SELECT w.content FROM social_tags w WHERE w.page_id = u.id AND w.property = '",
            $property,
            "' AND (SELECT COUNT(*) FROM social_tags i WHERE i.page_id = u.id AND i.property = 'og:image' \
              AND i.position < w.position) = 1 ORDER BY w.position LIMIT 1)"
        )
    };
}

macro_rules! card {
    () => {
        concat!("lower(", first!("twitter:card"), ")")
    };
}

/// Ob ein Rohwert keine absolute http(s)-Adresse mit Host ist; leer (keine Angabe) → NULL.
macro_rules! relative {
    ($property:literal) => {
        concat!(
            "(lower(",
            first!($property),
            ") NOT GLOB 'http://[^/?#]*' AND lower(",
            first!($property),
            ") NOT GLOB 'https://[^/?#]*')"
        )
    };
}

/// Spalte des Social-Bilds, das die Tabelle zeigt.
macro_rules! shown_image {
    ($field:literal) => {
        concat!(
            "(SELECT ",
            $field,
            " FROM social_images s WHERE s.url = CASE WHEN ",
            has!("og:image"),
            " THEN ",
            first!("og:image", "t.url"),
            " ELSE ",
            first!("twitter:image", "t.url"),
            " END)"
        )
    };
}

/// Mindestens ein geprüftes Social-Bild (`s`) der Seite erfüllt `$condition`; `t` ist die Angabe.
macro_rules! any_image {
    ($condition:expr) => {
        concat!(
            "EXISTS (SELECT 1 FROM social_tags t JOIN social_images s ON s.url = t.url \
             WHERE t.page_id = u.id AND t.property IN ('og:image', 'twitter:image') \
             AND NOT EXISTS (SELECT 1 FROM social_tags e WHERE e.page_id = t.page_id \
               AND e.property = t.property AND e.position < t.position) AND ",
            $condition,
            ")"
        )
    };
}

const POPULATION: &str = ":social = 1 AND u.is_internal = 1 AND u.in_tables = 1 \
    AND u.content_class = 'HTML' AND u.status_code = 200";

const MISSING_OG: &str = concat!(
    "NULLIF(substr(CASE WHEN ",
    has!("og:title"),
    " THEN '' ELSE ', title' END || CASE WHEN ",
    has!("og:type"),
    " THEN '' ELSE ', type' END || CASE WHEN ",
    has!("og:image"),
    " THEN '' ELSE ', image' END || CASE WHEN ",
    has!("og:url"),
    " THEN '' ELSE ', url' END, 3), '')"
);

macro_rules! any_og {
    () => {
        "EXISTS (SELECT 1 FROM social_tags t WHERE t.page_id = u.id \
         AND t.property > 'og:' AND t.property < 'og;')"
    };
}

macro_rules! no_title {
    () => {
        concat!(
            "CASE WHEN ",
            has!("twitter:title"),
            " OR ",
            has!("og:title"),
            " THEN '' ELSE ', title' END"
        )
    };
}

/// Fehlende Pflichtangaben der Card-Art; leer bei vollständiger, fehlender oder ungültiger Art.
macro_rules! missing_card {
    () => {
        concat!(
            "NULLIF(substr(CASE ", card!(),
            " WHEN 'summary' THEN ", no_title!(),
            " WHEN 'summary_large_image' THEN ", no_title!(),
            " || CASE WHEN ", has!("twitter:image"), " OR ", has!("og:image"), " THEN '' ELSE ', image' END",
            " WHEN 'player' THEN ", no_title!(),
            " || CASE WHEN ", has!("twitter:player"), " THEN '' ELSE ', player' END",
            " || CASE WHEN ", has!("twitter:player:width"), " THEN '' ELSE ', player:width' END",
            " || CASE WHEN ", has!("twitter:player:height"), " THEN '' ELSE ', player:height' END",
            " WHEN 'app' THEN CASE WHEN EXISTS (SELECT 1 FROM social_tags t WHERE t.page_id = u.id \
               AND t.property > 'twitter:app:id:' AND t.property < 'twitter:app:id;') THEN '' ELSE ', app:id' END",
            " END, 3), '')"
        )
    };
}

fn column(key: &'static str, sql: &'static str, kind: ColumnKind) -> ColumnDef {
    ColumnDef::new(key, sql, kind, true)
}

fn image_column(key: &'static str, sql: &'static str, kind: ColumnKind) -> ColumnDef {
    ColumnDef {
        needs: Some(Needs::Config("extraction.social_images")),
        ..column(key, sql, kind)
    }
}

fn filter(id: &'static str, predicate: &'static str) -> FilterDef {
    FilterDef {
        id,
        predicate,
        kind: FilterKind::Live,
        requires: vec![
            Requirement::Config("extraction.social"),
            Requirement::Captured(CAPTURED),
        ],
        ignore_non_indexable: false,
        default_columns: &[],
    }
}

fn image_filter(id: &'static str, predicate: &'static str) -> FilterDef {
    let mut def = filter(id, predicate);
    def.requires
        .insert(1, Requirement::Config("extraction.social_images"));
    def
}

fn params(cfg: &CrawlConfig) -> Vec<(&'static str, Value)> {
    let s = &cfg.social;
    let int = |n: u64| Value::Int(i64::try_from(n).unwrap_or(i64::MAX));
    vec![
        ("social", Value::Int(i64::from(cfg.extraction.social))),
        ("image_min", int(s.image_min_px.into())),
        ("image_width", int(s.image_recommended_width.into())),
        ("image_height", int(s.image_recommended_height.into())),
        ("image_bytes", int(s.image_max_bytes)),
    ]
}

/// Bildangaben je Seite für den Export „All Social Images“ (TECH-320): das erste `og:image` und, falls abweichend, das
/// eigene `twitter:image`. Spalten: Address, Image URL, Source, Status Code, Content Type, Size, Dimensions (WxH).
const IMAGE_ROWS: &str = "SELECT u.url, COALESCE(t.url, t.content), \
      CASE t.property WHEN 'og:image' THEN 'og' ELSE 'twitter' END, \
      s.status_code, s.content_type, s.size_bytes, s.width || 'x' || s.height \
    FROM urls u JOIN social_tags t ON t.page_id = u.id LEFT JOIN social_images s ON s.url = t.url \
    WHERE u.is_internal = 1 AND u.in_tables = 1 AND u.content_class = 'HTML' AND u.status_code = 200 \
      AND t.property IN ('og:image', 'twitter:image') \
      AND NOT EXISTS (SELECT 1 FROM social_tags e WHERE e.page_id = t.page_id \
        AND e.property = t.property AND e.position < t.position) \
      AND (t.property = 'og:image' OR COALESCE(t.url, t.content) IS NOT \
        (SELECT COALESCE(o.url, o.content) FROM social_tags o WHERE o.page_id = t.page_id \
          AND o.property = 'og:image' ORDER BY o.position LIMIT 1)) \
    ORDER BY u.url, t.property";

/// Liest [`IMAGE_ROWS`] zeilenweise.
pub fn stream_images<E: From<crate::ViewError>>(
    file: &os_store::CrawlFile,
    mut emit: impl FnMut(&[Value]) -> Result<(), E>,
) -> Result<u64, E> {
    let error = |e: rusqlite::Error| E::from(crate::ViewError::from(e));
    let mut stmt = file.conn().prepare(IMAGE_ROWS).map_err(error)?;
    let mut rows = stmt.query([]).map_err(error)?;
    let mut count = 0;
    while let Some(r) = rows.next().map_err(error)? {
        let text = |i: usize| -> Result<Value, E> {
            let value: Option<String> = r.get(i).map_err(error)?;
            Ok(value.map_or(Value::Null, Value::Text))
        };
        let int = |i: usize| -> Result<Value, E> {
            let value: Option<i64> = r.get(i).map_err(error)?;
            Ok(value.map_or(Value::Null, Value::Int))
        };
        emit(&[
            text(0)?,
            text(1)?,
            text(2)?,
            int(3)?,
            text(4)?,
            int(5)?,
            text(6)?,
        ])?;
        count += 1;
    }
    Ok(count)
}

#[rustfmt::skip]
pub fn tab() -> TabDef {
    use ColumnKind::{Int, Text, Url};
    TabDef {
        id: "Social",
        population: POPULATION,
        columns: vec![
            column("Address", "u.url", Url),
            column("Indexability", "u.indexability", Text),
            column("Indexability Status", "u.indexability_status", Text),
            column("OG Title", first!("og:title"), Text),
            column("OG Description", first!("og:description"), Text),
            column("OG Type", first!("og:type"), Text),
            column("OG URL", first!("og:url", "COALESCE(t.url, t.content)"), Url),
            column("OG Image", first!("og:image", "COALESCE(t.url, t.content)"), Url),
            column("OG Image Width", image_attr!("og:image:width"), Text),
            column("OG Image Height", image_attr!("og:image:height"), Text),
            column("OG Site Name", first!("og:site_name"), Text),
            column("OG Locale", first!("og:locale"), Text),
            column("Twitter Card", first!("twitter:card"), Text),
            column("Twitter Title", first!("twitter:title"), Text),
            column("Twitter Description", first!("twitter:description"), Text),
            column("Twitter Image", first!("twitter:image", "COALESCE(t.url, t.content)"), Url),
            column("Twitter Site", first!("twitter:site"), Text),
            image_column("Social Image Status Code", shown_image!("s.status_code"), Int),
            image_column("Social Image Content Type", shown_image!("s.content_type"), Text),
            image_column("Social Image Size", shown_image!("s.size_bytes"), Int),
            image_column("Social Image Dimensions (WxH)", shown_image!("s.width || 'x' || s.height"), Text),
            column("Missing OG Properties", MISSING_OG, Text),
            column("Missing Card Properties", missing_card!(), Text),
        ],
        filters: vec![
            filter("All", "1"),
            filter("Open Graph Missing", concat!("NOT ", any_og!())),
            filter("Open Graph Incomplete", concat!(any_og!(), " AND NOT (", has!("og:title"), " AND ", has!("og:type"), " AND ", has!("og:image"), " AND ", has!("og:url"), ")")),
            filter("Open Graph Relative URL", concat!("(", relative!("og:url"), " OR ", relative!("og:image"), ")")),
            filter("Twitter Card Missing", concat!("NOT ", has!("twitter:card"))),
            filter("Twitter Card Invalid Type", concat!(card!(), " NOT IN ('summary', 'summary_large_image', 'player', 'app')")),
            filter("Twitter Card Incomplete", concat!(missing_card!(), " IS NOT NULL")),
            image_filter("Social Image Not 200", any_image!("s.status_code IS NOT 200")),
            image_filter("Social Image Unsupported Format", any_image!("s.status_code = 200 AND COALESCE(s.format, '') NOT IN ('JPEG', 'PNG', 'GIF', 'WebP')")),
            image_filter("Social Image Below Minimum Size", any_image!("s.status_code = 200 AND (s.width < :image_min OR s.height < :image_min)")),
            image_filter("Social Image Below Recommended Size", any_image!(concat!(
                "s.status_code = 200 AND s.width >= :image_min AND s.height >= :image_min \
                 AND (s.width < :image_width OR s.height < :image_height) \
                 AND (t.property = 'og:image' OR ", card!(), " = 'summary_large_image')"))),
            image_filter("Social Image Over {social.image_max_bytes} MB", any_image!("s.status_code = 200 AND s.size_bytes > :image_bytes")),
        ],
        default_sort: Vec::new(),
        params,
        hidden_population: None,
    }
}

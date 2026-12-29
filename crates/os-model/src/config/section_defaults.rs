//! Abschnitte, deren Standard vom Standard ihres Typs abweicht (CRAWL-132, OUT-220).
//!
//! Teilen sich mehrere Abschnitte einen Typ, füllt `#[serde(default)]` am Typ fehlende Felder mit dem Standard des Typs:
//! `[meta_description]` mit nur `min_chars` bekäme die Grenzen des Seitentitels. Solche Felder lesen sich deshalb mit
//! `deserialize_with` aus diesem Modul. `tests/config_partial_sections.rs` prüft alle Felder des Schemas.

use serde::{Deserialize, Deserializer};

use super::{CrawlConfig, SerpConfig, SerpDeviceConfig, SpiderConfig, StoreCrawl, TextLimits};

/// `$name` liest `$ty`; fehlende Felder kommen aus `$default`. Ein vergessenes Feld ist ein Übersetzungsfehler.
macro_rules! section {
    ($name:ident: $ty:ident { $($field:ident: $kind:ty),+ } = $default:expr) => {
        pub(super) fn $name<'de, D: Deserializer<'de>>(d: D) -> Result<$ty, D::Error> {
            #[derive(Deserialize)]
            #[serde(default)]
            struct Section {
                $($field: $kind),+
            }
            impl Default for Section {
                fn default() -> Self {
                    let $ty { $($field),+ } = $default;
                    Section { $($field),+ }
                }
            }
            let Section { $($field),+ } = Section::deserialize(d)?;
            Ok($ty { $($field),+ })
        }
    };
}

section!(meta_description: TextLimits { max_chars: u32, min_chars: u32, max_px: u32, min_px: u32 }
    = CrawlConfig::default().meta_description);
section!(hreflang: StoreCrawl { store: bool, crawl: bool } = SpiderConfig::default().hreflang);
section!(pagination: StoreCrawl { store: bool, crawl: bool } = SpiderConfig::default().pagination);
section!(amp: StoreCrawl { store: bool, crawl: bool } = SpiderConfig::default().amp);
section!(mobile_alternate: StoreCrawl { store: bool, crawl: bool }
    = SpiderConfig::default().mobile_alternate);
section!(serp_mobile: SerpDeviceConfig {
    title_max_px: Option<u32>, description_max_px: Option<u32>, title_font_px: f64, description_font_px: f64
} = SerpConfig::default().mobile);
section!(serp_tablet: SerpDeviceConfig {
    title_max_px: Option<u32>, description_max_px: Option<u32>, title_font_px: f64, description_font_px: f64
} = SerpConfig::default().tablet);

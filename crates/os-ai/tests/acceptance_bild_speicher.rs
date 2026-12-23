//! Unabhängige Abnahme von AI-026: Ein Bild mit zu großen Maßen im Dateikopf wird ohne Dekodieren abgewiesen
//! („Speicherzuwachs < 50 MiB“). Eigenes Testprogramm, weil ein zählender Speicherverwalter mitläuft.
// acceptance: independent

#[path = "../../os-app/tests/acceptance_bild_support/grafik.rs"]
mod grafik;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

use os_ai::decisions::input::images::prepare_for_provider;
use os_ai::AiStatus;

static JETZT: AtomicUsize = AtomicUsize::new(0);
static HOECHSTENS: AtomicUsize = AtomicUsize::new(0);

struct Zaehler;

fn dazu(n: usize) {
    let jetzt = JETZT.fetch_add(n, SeqCst) + n;
    HOECHSTENS.fetch_max(jetzt, SeqCst);
}

// SAFETY: reicht jeden Aufruf unverändert an den Systemverwalter weiter und zählt nur die Größen.
unsafe impl GlobalAlloc for Zaehler {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        dazu(l.size());
        unsafe { System.alloc(l) }
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        dazu(l.size());
        unsafe { System.alloc_zeroed(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        JETZT.fetch_sub(l.size(), SeqCst);
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, neu: usize) -> *mut u8 {
        dazu(neu);
        JETZT.fetch_sub(l.size(), SeqCst);
        unsafe { System.realloc(p, l, neu) }
    }
}

#[global_allocator]
static SPEICHER: Zaehler = Zaehler;

// spec: AI-026
#[test]
fn zu_grosse_masse_im_dateikopf_werden_nicht_dekodiert() {
    for (name, bytes) in [
        ("PNG", grafik::png_kopf(20_000, 20_000)),
        ("WebP", grafik::webp_kopf(16_000, 16_000)),
        ("GIF", {
            let mut g = grafik::gif(10, 10, &[1]);
            // Maße im Dateikopf (logischer Bildschirm).
            g[6..10].copy_from_slice(&[0xFF, 0xFF, 0xFF, 0xFF]);
            g
        }),
    ] {
        let vorher = JETZT.load(SeqCst);
        HOECHSTENS.store(vorher, SeqCst);
        let r = prepare_for_provider(&bytes, "openai", 20 * 1024 * 1024);
        let zuwachs = HOECHSTENS.load(SeqCst).saturating_sub(vorher);
        assert_eq!(r, Err(AiStatus::SkippedImageTooLarge), "{name}");
        assert!(zuwachs < 50 * 1024 * 1024, "{name}: {zuwachs} Bytes");
    }
}

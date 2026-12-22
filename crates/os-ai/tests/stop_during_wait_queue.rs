//! Pause der KI-Warteschlange während des Crawls (erstes Strg+C der CLI, „Pause“ der App) in einer Wartezeit von einer
//! Stunde: Die Sitzung endet sofort, ohne weiteren Request (08 AI-020). [`HANG`] greift nur bei einem Hänger.
#[path = "run_support.rs"]
mod rs;

use std::sync::Arc;
use std::time::Duration;

use os_ai::run::{DecisionQueue, EnvFactory};
use os_model::ai::hook::{AiQueue, AiQueueEnd, AiQueueStart};
use rs::*;

const HANG: Duration = Duration::from_secs(20);

// spec: AI-020 [M4]
// spec: OUT-206
#[tokio::test]
async fn pausing_the_queue_ends_a_provider_wait_at_once() {
    for end in [AiQueueEnd::Paused, AiQueueEnd::Stopped] {
        let mock = Mock::start().await;
        let dir = tmp("stop-queue");
        let pages = site_pages("site");
        let path = crawl_file(&dir.0, &pages);
        let cfg = config(&[t_page_type()], 5_000_000);
        scenario(&mock, "openai", "429-retry-after-3600", 1).await;
        let env = env(&mock, &["openai"], NO_CONFIRMATION);
        let factory: EnvFactory = Arc::new(move |_, _| Ok(env.clone()));
        let session = DecisionQueue::new(factory)
            .begin(AiQueueStart {
                crawl_file: path.clone(),
                config: cfg,
                resumed: false,
                owner_kind: "cli",
                existing: None,
            })
            .unwrap();
        for p in &pages {
            session.page(p.clone());
        }
        mock.until("erster Request", |_| !mock.posts(DECISIONS).is_empty())
            .await;
        tokio::time::timeout(HANG, session.end(end))
            .await
            .expect("die Warteschlange hängt in der Wartezeit");
        assert_eq!(mock.posts(DECISIONS).len(), 1, "keine Wiederholung");
        let c = counts(&path, "t-page-type");
        assert_eq!(d01::count(&c, "Pending"), 22, "{c:?}");
        assert_eq!(logged(&path), 1);
    }
}

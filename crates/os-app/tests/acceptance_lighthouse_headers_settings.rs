//! Unabhängige Abnahme: Das Umstellen von „Eigene Header an Lighthouse senden“ löst die Frage „Löschen und neu laden“
//! nicht aus (04 INTEG-132, Nachtrag 28.12.2026, Regel 5; INTEG-010).
// acceptance: independent
// Der Test zählt die gespeicherten Werte direkt in der Crawl-Datei.
#![allow(clippy::disallowed_methods)]
#[path = "cmd_api_support.rs"]
mod support;
use support::*;

// spec: INTEG-132
// spec: INTEG-010
// acceptance: independent
#[tokio::test]
async fn switching_send_headers_keeps_the_data_without_a_question() {
    let h = Harness::new().await;
    h.connect().await;
    h.source(ApiKind::Psi);
    let fetched = h
        .op(
            "api.fetch",
            json!({"kinds":["psi"],"scope":{"kind":"missing"}}),
        )
        .await
        .unwrap();
    assert!(fetched["fetched"].as_u64().unwrap() > 0, "{fetched}");
    let count = || async {
        h.app
            .read_pool()
            .run(h.key.clone(), |file, _| {
                Ok(file.conn().query_row(
                    "SELECT COUNT(*) FROM api_values WHERE source='psi'",
                    [],
                    |r| r.get::<_, u64>(0),
                )?)
            })
            .await
            .unwrap()
    };
    let before = count().await;
    assert!(before > 0);

    let mut settings = h
        .call("api.getSettings", json!({"kind":"psi"}))
        .await
        .unwrap();
    assert_eq!(settings["values"]["send_headers"], false, "Standard aus");
    for on in [true, false] {
        settings["values"]["send_headers"] = json!(on);
        let result = h
            .call(
                "api.setSettings",
                json!({"kind":"psi","settings":settings,"decision":"ask"}),
            )
            .await
            .unwrap();
        for field in ["confirmationRequired", "invalidated", "dataStale"] {
            assert_eq!(result[field], false, "auf {on}: {result}");
        }
        let saved = h
            .call("api.getSettings", json!({"kind":"psi"}))
            .await
            .unwrap();
        assert_eq!(saved["values"]["send_headers"], on, "gespeichert");
        assert_eq!(count().await, before, "Daten bleiben");
    }
    h.server.stop().await;
}

//! Hinweis der CLI, wenn ein KI-Anbieter pausiert (08 AI-017, 04 INTEG-007): eine Zeile auf stderr je Pause mit Anbieter
//! und Uhrzeit, damit ein wartender Lauf nicht wie ein hängender aussieht. stdout bleibt unberührt.
use std::path::Path;

use os_ai::limits::{PauseNotice, PauseReason};
use os_model::Timestamp;

use crate::reporter::Reporter;

/// Abweichung desselben Pausenendes zwischen zwei Abfragen (die Restzeit wird jedes Mal neu in Wanduhrzeit gerechnet).
const SAME_END_MS: i64 = 1_000;

/// Schon gemeldete Pausen eines Laufs.
#[derive(Default)]
pub struct AiPauses {
    /// Anbieter, Grund, gemeldetes Ende (Unix-Millisekunden).
    announced: Vec<(String, PauseReason, i64)>,
}

impl AiPauses {
    /// Meldet neue Pausen der KI-Läufe dieses Prozesses auf `crawl_file`.
    pub fn report(&mut self, crawl_file: &Path, rep: &Reporter) {
        let now = Timestamp::now_utc().unix_millis();
        for line in self.lines(&os_ai::run::controls().pauses(crawl_file), now) {
            rep.info(line);
        }
    }

    /// Zeilen der noch nicht gemeldeten Pausen. Eine verlängerte Pause ist eine neue.
    fn lines(&mut self, notices: &[PauseNotice], now_unix_millis: i64) -> Vec<String> {
        let mut out = Vec::new();
        for n in notices {
            let known = self
                .announced
                .iter_mut()
                .find(|(p, r, _)| *p == n.provider && *r == n.reason);
            match known {
                Some((_, _, until)) if n.until_unix_millis <= *until + SAME_END_MS => continue,
                Some((_, _, until)) => *until = n.until_unix_millis,
                None => self
                    .announced
                    .push((n.provider.clone(), n.reason, n.until_unix_millis)),
            }
            let name = os_ai::run::job::provider_name(&n.provider);
            let time = local_time(n.until_unix_millis, now_unix_millis);
            out.push(match n.reason {
                PauseReason::RateLimit => n.rate_limit_text(name, &time),
                PauseReason::CircuitBreaker => {
                    format!("{name} pausiert bis {time} (zu viele Fehler in Folge)")
                }
            });
        }
        out
    }
}

/// Ortszeit `HH:MM:SS`; an einem anderen Tag als heute mit Datum.
fn local_time(at_unix_millis: i64, now_unix_millis: i64) -> String {
    let at = Timestamp::from_unix_millis(at_unix_millis).to_export();
    let today = Timestamp::from_unix_millis(now_unix_millis).to_export();
    let (date, time) = (&at[..10], &at[11..19]);
    if today.starts_with(date) {
        time.to_string()
    } else {
        format!("{date} {time}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_798_000_000_000;

    fn notice(provider: &str, reason: PauseReason, until: i64) -> PauseNotice {
        PauseNotice {
            provider: provider.into(),
            reason,
            until_unix_millis: until,
        }
    }

    // spec: AI-017
    #[test]
    fn every_pause_is_named_once_with_provider_and_time() {
        let mut pauses = AiPauses::default();
        let until = NOW + 60_000;
        let first = pauses.lines(&[notice("openai", PauseReason::RateLimit, until)], NOW);
        let time = local_time(until, NOW);
        assert_eq!(first, [format!("OpenAI pausiert bis {time} (Rate-Limit)")]);
        // Dieselbe Pause, Ende um Millisekunden verrechnet: keine zweite Zeile.
        let again = [notice("openai", PauseReason::RateLimit, until + 3)];
        assert!(pauses.lines(&again, NOW + 1_000).is_empty());
        // Neue Pause desselben Anbieters, anderer Grund, anderer Anbieter: je eine Zeile.
        let next = [
            notice("openai", PauseReason::RateLimit, until + 90_000),
            notice("openai", PauseReason::CircuitBreaker, until),
            notice("anthropic", PauseReason::RateLimit, until),
        ];
        assert_eq!(pauses.lines(&next, NOW).len(), 3);
        assert!(pauses.lines(&next, NOW).is_empty());
    }

    // spec: AI-017
    #[test]
    fn a_pause_until_another_day_names_the_date() {
        let same = local_time(NOW, NOW);
        assert_eq!(same.len(), 8, "{same}");
        let later = local_time(NOW + 3 * 86_400_000, NOW);
        assert_eq!(later.len(), 19, "{later}");
    }
}

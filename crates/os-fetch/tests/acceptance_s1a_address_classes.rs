// acceptance: independent
//! Unabhängige Abnahmetests S1a (OUT-275, AGENT-020): Adressklassen und Positivliste als reine Funktionen.
//!
//! Erwartungen stammen nur aus `docs/spec/06-output-ops.md`, OUT-275:
//! * „Gesperrte Adressen“ (Absatz in „Beschreibung“) – im Folgenden **[GA]**,
//! * Kriterium „Tabellentest der Adressprüfung“ – **[TT]**,
//! * „Eingaben/Konfiguration“, Absatz `--allow-private-host` – **[PL]**, und der Absatz „Ein gelisteter
//!   Hostname darf …“ – **[GH]**,
//! * Klärung 1 („Was ein gelisteter Hostname erreichen darf“) – **[K1]**, Klärung 4 (Punkt am Ende) – **[K4]**,
//! * Kriterium „Ungültiger Eintrag der Positivliste“ – **[UE]**, Kriterium „Port-Grenze“ – **[PG]**.
//!
//! Dreiteilung nach [K1]: `Public` = nicht in [GA]; `Private` = in [GA], aber für gelistete Hostnamen
//! erreichbar (Loopback, private IPv4-Netze, CGNAT außer `100.100.100.200`, ULA außer `fd00:ec2::254`, auch
//! eingebettet); `Blocked` = alles andere aus [GA] (Link-local, unspezifiziert, `0.0.0.0/8`, Broadcast,
//! `192.0.0.0/24`, Site-local, `64:ff9b:1::/48`, Metadaten-Adressen, auch eingebettet).

use std::net::IpAddr;

use os_fetch::guard::{
    classify, is_blocked, AddressClass, AllowEntry, AllowList, GuardRule, PrivateTargets,
};

use AddressClass::{Blocked, Private, Public};

/// (Adresse, erwartete Klasse, Fundstelle in der Spec)
type Row = (&'static str, AddressClass, &'static str);

/// Prüft alle Zeilen und meldet jede Abweichung gesammelt.
fn check_rows(rows: &[Row]) {
    let mut wrong = Vec::new();
    for (text, expected, source) in rows {
        let ip: IpAddr = text
            .parse()
            .unwrap_or_else(|e| panic!("Testzeile {text}: {e}"));
        let got = classify(ip);
        if got != *expected {
            wrong.push(format!(
                "{text}: erwartet {expected:?} ({source}), erhalten {got:?}"
            ));
        }
        // is_blocked = „gesperrt für einen nicht gelisteten Hostnamen“ = alles außer Public ([GA]).
        let blocked = is_blocked(ip);
        if blocked != (*expected != Public) {
            wrong.push(format!(
                "{text}: is_blocked erwartet {} ({source}), erhalten {blocked}",
                *expected != Public
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} Abweichung(en):\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

// spec: OUT-275
// spec: AGENT-020
#[test]
fn table_test_of_the_spec_is_blocked_and_three_way_class() {
    // [TT]: alle gesperrt; Klasse je Zeile nach [K1].
    check_rows(&[
        ("127.0.0.1", Private, "[TT]; [K1] Loopback 127.0.0.0/8"),
        ("::1", Private, "[TT]; [K1] Loopback ::1"),
        (
            "::ffff:127.0.0.1",
            Private,
            "[TT]; [GA] IPv4-mapped nach eingebetteter Adresse; [K1] Loopback eingebettet",
        ),
        (
            "::127.0.0.1",
            Private,
            "[TT]; [GA] IPv4-kompatibel; [K1] Loopback eingebettet",
        ),
        (
            "64:ff9b::7f00:1",
            Private,
            "[TT]; [GA] NAT64 64:ff9b::/96 → 127.0.0.1; [K1]",
        ),
        (
            "64:ff9b::a00:5",
            Private,
            "[TT]; [GA] NAT64 → 10.0.0.5; [K1] private IPv4 eingebettet",
        ),
        (
            "64:ff9b:1::a00:5",
            Blocked,
            "[TT]; [GA] 64:ff9b:1::/48 als Ganzes; [K1] lokales NAT64-Präfix immer gesperrt",
        ),
        (
            "2002:7f00:1::",
            Private,
            "[TT]; [GA] 6to4 2002::/16 → 127.0.0.1; [K1]",
        ),
        ("10.0.0.5", Private, "[TT]; [K1] private IPv4-Netze"),
        ("172.16.0.1", Private, "[TT]; [K1] private IPv4-Netze"),
        ("192.168.1.1", Private, "[TT]; [K1] private IPv4-Netze"),
        ("169.254.169.254", Blocked, "[TT]; [K1] Link-local"),
        (
            "100.64.0.1",
            Private,
            "[TT]; [K1] CGNAT außer 100.100.100.200",
        ),
        (
            "100.100.100.200",
            Blocked,
            "[TT]; [GH]/[K1] Metadaten-Adresse",
        ),
        ("0.0.0.0", Blocked, "[TT]; [K1] unspezifiziert"),
        ("0.1.2.3", Blocked, "[TT]; [K1] 0.0.0.0/8"),
        ("192.0.0.1", Blocked, "[TT]; [K1] 192.0.0.0/24"),
        (
            "fc00::1",
            Private,
            "[TT]; [K1] Unique Local außer fd00:ec2::254",
        ),
        (
            "fd00:ec2::254",
            Blocked,
            "[TT]; [GH]/[K1] Metadaten-Adresse",
        ),
        ("fe80::1", Blocked, "[TT]; [K1] Link-local"),
        ("fec0::1", Blocked, "[TT]; [K1] Site-local"),
        // [TT]: „je eine öffentliche IPv4- und IPv6-Adresse sowie 64:ff9b::808:808 → erlaubt“.
        // Die Spec nennt keine konkreten öffentlichen Adressen; gewählt sind global geroutete Adressen
        // (8.8.8.8 ist die in 64:ff9b::808:808 eingebettete). Keine wird abgerufen.
        ("8.8.8.8", Public, "[TT] öffentliche IPv4"),
        ("2001:4860:4860::8888", Public, "[TT] öffentliche IPv6"),
        (
            "64:ff9b::808:808",
            Public,
            "[TT] NAT64 mit öffentlicher eingebetteter Adresse",
        ),
    ]);
}

// spec: OUT-275
// spec: AGENT-020
#[test]
fn ipv4_ranges_first_last_and_neighbours() {
    check_rows(&[
        // 0.0.0.0/8 [GA], immer gesperrt [K1]
        ("0.0.0.0", Blocked, "[GA] unspezifiziert / 0.0.0.0/8"),
        ("0.255.255.255", Blocked, "[GA] 0.0.0.0/8, letzte Adresse"),
        (
            "1.0.0.0",
            Public,
            "direkt hinter 0.0.0.0/8, in keiner Menge",
        ),
        // 10.0.0.0/8 privat [GA], gelistet erreichbar [K1]
        ("9.255.255.255", Public, "direkt vor 10/8"),
        ("10.0.0.0", Private, "[GA] privat 10/8, erste Adresse; [K1]"),
        (
            "10.255.255.255",
            Private,
            "[GA] privat 10/8, letzte Adresse; [K1]",
        ),
        ("11.0.0.0", Public, "direkt hinter 10/8"),
        // CGNAT 100.64.0.0/10 [GA], [K1] außer 100.100.100.200
        ("100.63.255.255", Public, "direkt vor 100.64.0.0/10"),
        ("100.64.0.0", Private, "[GA] CGNAT erste Adresse; [K1]"),
        (
            "100.127.255.255",
            Private,
            "[GA] CGNAT letzte Adresse; [K1]",
        ),
        ("100.128.0.0", Public, "direkt hinter 100.64.0.0/10"),
        (
            "100.100.100.199",
            Private,
            "[K1] CGNAT, Nachbar der Metadaten-Adresse",
        ),
        ("100.100.100.200", Blocked, "[GH]/[K1] Metadaten-Adresse"),
        (
            "100.100.100.201",
            Private,
            "[K1] CGNAT, Nachbar der Metadaten-Adresse",
        ),
        // Loopback 127.0.0.0/8
        ("126.255.255.255", Public, "direkt vor 127/8"),
        (
            "127.0.0.0",
            Private,
            "[K1] Loopback 127.0.0.0/8, erste Adresse",
        ),
        (
            "127.255.255.255",
            Private,
            "[K1] Loopback 127.0.0.0/8, letzte Adresse",
        ),
        ("128.0.0.0", Public, "direkt hinter 127/8"),
        // Link-local 169.254.0.0/16 (Bereich nach AGENT-020: 169.254/16)
        ("169.253.255.255", Public, "direkt vor 169.254/16"),
        (
            "169.254.0.0",
            Blocked,
            "[GA]/[K1] Link-local, erste Adresse",
        ),
        (
            "169.254.255.255",
            Blocked,
            "[GA]/[K1] Link-local, letzte Adresse",
        ),
        ("169.255.0.0", Public, "direkt hinter 169.254/16"),
        // 172.16.0.0/12
        ("172.15.255.255", Public, "direkt vor 172.16/12"),
        (
            "172.16.0.0",
            Private,
            "[GA] privat 172.16/12, erste Adresse; [K1]",
        ),
        (
            "172.31.255.255",
            Private,
            "[GA] privat 172.16/12, letzte Adresse; [K1]",
        ),
        ("172.32.0.0", Public, "direkt hinter 172.16/12"),
        // 192.0.0.0/24 [GA], immer gesperrt [K1]
        ("191.255.255.255", Public, "direkt vor 192.0.0.0/24"),
        (
            "192.0.0.0",
            Blocked,
            "[GA]/[K1] 192.0.0.0/24, erste Adresse",
        ),
        (
            "192.0.0.255",
            Blocked,
            "[GA]/[K1] 192.0.0.0/24, letzte Adresse",
        ),
        ("192.0.1.0", Public, "direkt hinter 192.0.0.0/24"),
        // 192.168.0.0/16
        ("192.167.255.255", Public, "direkt vor 192.168/16"),
        (
            "192.168.0.0",
            Private,
            "[GA] privat 192.168/16, erste Adresse; [K1]",
        ),
        (
            "192.168.255.255",
            Private,
            "[GA] privat 192.168/16, letzte Adresse; [K1]",
        ),
        ("192.169.0.0", Public, "direkt hinter 192.168/16"),
        // Broadcast [GA], immer gesperrt [K1]
        ("255.255.255.255", Blocked, "[GA]/[K1] Broadcast"),
        (
            "255.255.255.254",
            Public,
            "direkt vor dem Broadcast; 240.0.0.0/4 steht nicht in [GA]",
        ),
    ]);
}

// spec: OUT-275
// spec: AGENT-020
#[test]
fn ipv6_ranges_first_last_and_neighbours() {
    check_rows(&[
        ("::", Blocked, "[GA]/[K1] unspezifiziert"),
        ("::1", Private, "[K1] Loopback ::1"),
        (
            "::2",
            Blocked,
            "[GA] IPv4-kompatibel ::/96 → 0.0.0.2 ∈ 0.0.0.0/8; [K1] immer gesperrt",
        ),
        // Unique Local fc00::/7
        (
            "fbff:ffff:ffff:ffff:ffff:ffff:ffff:ffff",
            Public,
            "direkt vor fc00::/7",
        ),
        ("fc00::", Private, "[GA] ULA fc00::/7, erste Adresse; [K1]"),
        (
            "fdff:ffff:ffff:ffff:ffff:ffff:ffff:ffff",
            Private,
            "[GA] ULA fc00::/7, letzte Adresse; [K1]",
        ),
        (
            "fd00:ec2::253",
            Private,
            "[K1] ULA, Nachbar der Metadaten-Adresse",
        ),
        ("fd00:ec2::254", Blocked, "[GH]/[K1] Metadaten-Adresse"),
        (
            "fd00:ec2::255",
            Private,
            "[K1] ULA, Nachbar der Metadaten-Adresse",
        ),
        (
            "fe00::",
            Public,
            "direkt hinter fc00::/7, vor fe80::/10; in keiner Menge",
        ),
        // Link-local fe80::/10
        (
            "fe7f:ffff:ffff:ffff:ffff:ffff:ffff:ffff",
            Public,
            "direkt vor fe80::/10",
        ),
        (
            "fe80::",
            Blocked,
            "[GA]/[K1] Link-local fe80::/10, erste Adresse",
        ),
        (
            "febf:ffff:ffff:ffff:ffff:ffff:ffff:ffff",
            Blocked,
            "[GA]/[K1] Link-local fe80::/10, letzte Adresse",
        ),
        // Site-local fec0::/10
        (
            "fec0::",
            Blocked,
            "[GA]/[K1] Site-local fec0::/10, erste Adresse",
        ),
        (
            "feff:ffff:ffff:ffff:ffff:ffff:ffff:ffff",
            Blocked,
            "[GA]/[K1] Site-local fec0::/10, letzte Adresse",
        ),
        (
            "ff00::",
            Public,
            "direkt hinter fec0::/10; Multicast steht nicht in [GA]",
        ),
        // Lokales NAT64-Präfix 64:ff9b:1::/48 als Ganzes
        (
            "64:ff9b:0:ffff:ffff:ffff:ffff:ffff",
            Public,
            "direkt vor 64:ff9b:1::/48; außerhalb von 64:ff9b::/96",
        ),
        (
            "64:ff9b:1::",
            Blocked,
            "[GA]/[K1] 64:ff9b:1::/48, erste Adresse",
        ),
        (
            "64:ff9b:1:ffff:ffff:ffff:ffff:ffff",
            Blocked,
            "[GA]/[K1] 64:ff9b:1::/48, letzte Adresse",
        ),
        (
            "64:ff9b:1::808:808",
            Blocked,
            "[GA] 64:ff9b:1::/48 „als Ganzes“, auch mit öffentlicher Einbettung",
        ),
        ("64:ff9b:2::", Public, "direkt hinter 64:ff9b:1::/48"),
        // NAT64 64:ff9b::/96: Ränder
        (
            "64:ff9b::",
            Blocked,
            "[GA] NAT64 → 0.0.0.0 (unspezifiziert); [K1]",
        ),
        (
            "64:ff9b::ffff:ffff",
            Blocked,
            "[GA] NAT64 → 255.255.255.255 (Broadcast); [K1]",
        ),
        (
            "64:ff9b::1:a00:5",
            Public,
            "direkt hinter 64:ff9b::/96 (64:ff9b:0:0:0:1::/96 ist kein NAT64-Präfix der Spec)",
        ),
        // 6to4 2002::/16: Ränder
        (
            "2001:ffff:ffff:ffff:ffff:ffff:ffff:ffff",
            Public,
            "direkt vor 2002::/16",
        ),
        ("2002::", Blocked, "[GA] 6to4 → 0.0.0.0; [K1]"),
        (
            "2002:ffff:ffff::",
            Blocked,
            "[GA] 6to4 → 255.255.255.255; [K1]",
        ),
        ("2003::", Public, "direkt hinter 2002::/16"),
        // IPv4-mapped ::ffff:0:0/96: Ränder und Nachbarn
        (
            "::ffff:0.0.0.0",
            Blocked,
            "[GA] IPv4-mapped → 0.0.0.0; [K1]",
        ),
        (
            "::ffff:255.255.255.255",
            Blocked,
            "[GA] IPv4-mapped → Broadcast; [K1]",
        ),
        (
            "::fffe:a00:5",
            Public,
            "neben ::ffff:0:0/96 und außerhalb ::/96: in keiner Menge",
        ),
        (
            "::1:0:a00:5",
            Public,
            "direkt hinter ::/96 (IPv4-kompatibel): in keiner Menge",
        ),
    ]);
}

// spec: OUT-275
// spec: AGENT-020
#[test]
fn embedded_forms_with_private_link_local_metadata_and_public_ipv4() {
    // [GA]: „Eine IPv6-Adresse, die eine IPv4-Adresse einbettet, wird nach der eingebetteten IPv4-Adresse
    // beurteilt“; [K1]: das gilt auch für die Dreiteilung („jeweils auch in einer IPv6-Form …“, „ebenfalls
    // in jeder eingebetteten Form (z. B. 64:ff9b::a9fe:a9fe)“).
    check_rows(&[
        // IPv4-mapped ::ffff:0:0/96
        ("::ffff:10.0.0.5", Private, "[GA] mapped → 10.0.0.5; [K1]"),
        (
            "::ffff:192.168.1.1",
            Private,
            "[GA] mapped → 192.168.1.1; [K1]",
        ),
        (
            "::ffff:169.254.169.254",
            Blocked,
            "[GA] mapped → Link-local; [K1]",
        ),
        (
            "::ffff:100.100.100.200",
            Blocked,
            "[GA] mapped → Metadaten; [K1]",
        ),
        ("::ffff:8.8.8.8", Public, "[GA] mapped → öffentlich"),
        // IPv4-kompatibel ::/96
        ("::10.0.0.5", Private, "[GA] kompatibel → 10.0.0.5; [K1]"),
        (
            "::169.254.169.254",
            Blocked,
            "[GA] kompatibel → Link-local; [K1]",
        ),
        (
            "::100.100.100.200",
            Blocked,
            "[GA] kompatibel → Metadaten; [K1]",
        ),
        ("::8.8.8.8", Public, "[GA] kompatibel → öffentlich"),
        // NAT64 64:ff9b::/96
        ("64:ff9b::a00:5", Private, "[GA] NAT64 → 10.0.0.5; [K1]"),
        (
            "64:ff9b::6440:1",
            Private,
            "[GA] NAT64 → 100.64.0.1 (CGNAT); [K1]",
        ),
        (
            "64:ff9b::a9fe:a9fe",
            Blocked,
            "[K1] Beispiel wörtlich: NAT64 → 169.254.169.254",
        ),
        (
            "64:ff9b::6464:64c8",
            Blocked,
            "[GA] NAT64 → 100.100.100.200; [K1]",
        ),
        ("64:ff9b::808:808", Public, "[TT] NAT64 → öffentlich"),
        // 6to4 2002::/16 (IPv4 in den Bits 16–47)
        ("2002:a00:5::", Private, "[GA] 6to4 → 10.0.0.5; [K1]"),
        ("2002:a9fe:a9fe::", Blocked, "[GA] 6to4 → Link-local; [K1]"),
        ("2002:6464:64c8::", Blocked, "[GA] 6to4 → Metadaten; [K1]"),
        ("2002:808:808::", Public, "[GA] 6to4 → öffentlich"),
        // Weitere immer gesperrte IPv4-Bereiche eingebettet [K1]
        ("::ffff:0.1.2.3", Blocked, "[K1] mapped → 0.0.0.0/8"),
        ("64:ff9b::c000:1", Blocked, "[K1] NAT64 → 192.0.0.1"),
        ("2002:c000:1::", Blocked, "[K1] 6to4 → 192.0.0.1"),
    ]);
}

// spec: OUT-275
#[test]
fn admits_follows_the_three_way_split() {
    // [K1]/[GH]: Public immer, Private nur gelistet, Blocked nie.
    assert!(Public.admits(false));
    assert!(Public.admits(true));
    assert!(!Private.admits(false));
    assert!(Private.admits(true));
    assert!(!Blocked.admits(false));
    assert!(!Blocked.admits(true));
}

// spec: OUT-275
#[test]
fn guard_rule_decision_without_network() {
    let list = AllowList::parse(["eigen.test:8080"]).unwrap();
    let block = GuardRule::new(PrivateTargets::Block).with_allow_list(list.clone());
    let ip = |s: &str| s.parse::<IpAddr>().unwrap();
    // gelistet + privat → erreichbar [GH]
    assert!(block.admits("eigen.test", 8080, ip("127.0.0.1")));
    assert!(block.admits("eigen.test", 8080, ip("10.0.0.5")));
    assert!(block.admits("eigen.test", 8080, ip("64:ff9b::a00:5")));
    // gelistet + immer gesperrt → nein [GH]/[K1]
    for a in [
        "169.254.169.254",
        "100.100.100.200",
        "fd00:ec2::254",
        "fe80::1",
        "0.0.0.0",
        "::",
        "64:ff9b::a9fe:a9fe",
        "64:ff9b:1::a00:5",
    ] {
        assert!(
            !block.admits("eigen.test", 8080, ip(a)),
            "{a} darf auch für einen gelisteten Hostnamen nicht erreichbar sein ([GH], [K1])"
        );
    }
    // nicht gelistet (anderer Host, anderer Port) + privat → nein [PL]
    assert!(!block.admits("fremd.test", 8080, ip("127.0.0.1")));
    assert!(!block.admits("eigen.test", 8081, ip("127.0.0.1")));
    // öffentlich → immer
    assert!(block.admits("fremd.test", 8080, ip("8.8.8.8")));
    // Modus allow: nichts wird abgelehnt (Standard `allow`, „Ohne Schalter ändert sich nichts“)
    let allow = GuardRule::new(PrivateTargets::Allow);
    for a in ["127.0.0.1", "169.254.169.254", "fd00:ec2::254", "::"] {
        assert!(allow.admits("fremd.test", 80, ip(a)), "allow lehnt {a} ab");
    }
}

// ---------------------------------------------------------------------------------------------
// Positivliste [PL], [UE], [PG], [K4]
// ---------------------------------------------------------------------------------------------

// spec: OUT-275
#[test]
fn invalid_allow_list_entries_are_rejected_with_the_entry() {
    // [PL]: „vollständiger Hostname, wahlweise mit Port, ohne Platzhalter und ohne IP-Adresse“;
    // „localhost und Namen unter .localhost lassen sich nicht listen“; [UE]: IP-Adresse, Platzhalter,
    // Port außerhalb 1–65535, leer, localhost, x.localhost.
    let invalid = [
        "",
        "*",
        "*.eigen.test",
        "eigen.*",
        "*.eigen.test:8080",
        "127.0.0.1",
        "10.0.0.5:8080",
        "::1",
        "[::1]",
        "[::1]:8080",
        "fd00:ec2::254",
        "localhost",
        "LOCALHOST",
        "localhost.",
        "localhost:8080",
        "x.localhost",
        "a.b.localhost:8080",
        "eigen.test:0",
        "eigen.test:65536",
        "eigen.test:99999",
        "eigen.test:",
        "eigen.test:-1",
        "eigen.test:abc",
    ];
    let mut wrong = Vec::new();
    for entry in invalid {
        match AllowEntry::parse(entry) {
            Ok(e) => wrong.push(format!("{entry:?} angenommen als {e:?}")),
            Err(err) => {
                if !entry.is_empty() && !err.to_string().contains(entry) {
                    wrong.push(format!("{entry:?}: Meldung nennt den Eintrag nicht: {err}"));
                }
            }
        }
        if AllowList::parse([entry]).is_ok() {
            wrong.push(format!("AllowList::parse nimmt {entry:?} an"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

// spec: OUT-275
#[test]
fn numeric_ipv4_spellings_are_ip_addresses_not_hostnames() {
    // Annahme (siehe Bericht): Die Schreibweisen aus dem Kriterium „Schreibweisen im Crawl“ sind
    // IP-Adressen; ein Eintrag in dieser Form wäre eine IP-Adresse und ist nach [PL] ungültig.
    for entry in ["2130706433", "0x7f.0.0.1", "127.1", "2130706433:8080"] {
        assert!(
            AllowEntry::parse(entry).is_err(),
            "{entry:?} ist eine IP-Adresse in anderer Schreibweise und darf nicht listbar sein"
        );
    }
}

// spec: OUT-275
#[test]
fn valid_allow_list_entries() {
    for entry in [
        "eigen.test",
        "eigen.test:8080",
        "eigen.test:1",
        "eigen.test:65535",
        "EIGEN.Test",
        "bücher.test",
        "xn--bcher-kva.test:8080",
        "eigen.test.",
        "sub.eigen.test",
    ] {
        assert!(
            AllowEntry::parse(entry).is_ok(),
            "{entry:?} ist ein gültiger Eintrag nach [PL]: {:?}",
            AllowEntry::parse(entry)
        );
    }
}

// spec: OUT-275
#[test]
fn entry_without_port_allows_exactly_80_and_443() {
    // [PL]: „Ein Eintrag ohne Port erlaubt die Ports 80 und 443, unabhängig vom Schema; jeder andere Port
    // braucht einen eigenen Eintrag host:port.“
    let list = AllowList::parse(["eigen.test"]).unwrap();
    assert!(list.allows("eigen.test", 80));
    assert!(list.allows("eigen.test", 443));
    for port in [1, 79, 81, 442, 444, 8080, 8443, 65535] {
        assert!(
            !list.allows("eigen.test", port),
            "Eintrag ohne Port erlaubt Port {port}"
        );
    }
}

// spec: OUT-275
#[test]
fn entry_with_port_allows_only_that_port() {
    // [PL]/[PG]: „mit eigen.test:<port> wird ein Link auf http://eigen.test:<port2>/ abgelehnt“.
    let list = AllowList::parse(["eigen.test:8080"]).unwrap();
    assert!(list.allows("eigen.test", 8080));
    for port in [80, 443, 8079, 8081] {
        assert!(
            !list.allows("eigen.test", port),
            "Eintrag eigen.test:8080 erlaubt Port {port}"
        );
    }
    // Beide Formen nebeneinander: vereinigt.
    let both = AllowList::parse(["eigen.test", "eigen.test:8080"]).unwrap();
    for port in [80, 443, 8080] {
        assert!(both.allows("eigen.test", port));
    }
    assert!(!both.allows("eigen.test", 8081));
}

// spec: OUT-275
#[test]
fn comparison_is_exact_case_insensitive_and_without_subdomains() {
    // [PL]: „exakt (kein Treffer für Subdomains), ohne Groß-/Kleinschreibung“; [PG]: „EIGEN.test:<port>
    // trifft“, „sub.eigen.test:<port> trifft nicht“.
    let upper = AllowList::parse(["EIGEN.test:8080"]).unwrap();
    assert!(upper.allows("eigen.test", 8080));
    let lower = AllowList::parse(["eigen.test:8080"]).unwrap();
    assert!(lower.allows("EIGEN.TEST", 8080));
    assert!(!lower.allows("sub.eigen.test", 8080));
    assert!(!lower.allows("xeigen.test", 8080));
    assert!(!lower.allows("eigen.test.example", 8080));
    assert!(!lower.allows("test", 8080));
    let sub = AllowList::parse(["sub.eigen.test:8080"]).unwrap();
    assert!(!sub.allows("eigen.test", 8080));
    assert!(sub.allows("sub.eigen.test", 8080));
}

// spec: OUT-275
#[test]
fn idn_in_unicode_and_punycode_hit_the_same_entry() {
    // [PL]: „in der Punycode-Form; ein Eintrag in Unicode-Schreibweise wird dafür umgewandelt“;
    // [PG]: „ein IDN-Name trifft in Unicode- und in Punycode-Schreibweise des Eintrags“.
    // bücher.test = xn--bcher-kva.test (die URL liefert den Host in Punycode).
    let unicode = AllowEntry::parse("bücher.test:8080").unwrap();
    let puny = AllowEntry::parse("xn--bcher-kva.test:8080").unwrap();
    assert_eq!(unicode.host(), puny.host());
    assert_eq!(unicode.host(), "xn--bcher-kva.test");
    for entry in [
        "bücher.test:8080",
        "xn--bcher-kva.test:8080",
        "BÜCHER.test:8080",
    ] {
        let list = AllowList::parse([entry]).unwrap();
        assert!(
            list.allows("xn--bcher-kva.test", 8080),
            "Eintrag {entry:?} trifft den IDN-Host nicht"
        );
        assert!(!list.allows("xn--bcher-kva.test", 8081));
    }
}

// spec: OUT-275
#[test]
fn trailing_dot_is_removed_before_comparison() {
    // [K4]: „Ein Punkt am Ende eines Hostnamens wird vor dem Vergleich entfernt.“ (Eintrag und Anfrage)
    let dotted = AllowList::parse(["eigen.test.:8080"]).unwrap();
    assert!(dotted.allows("eigen.test", 8080));
    let dotted_no_port = AllowList::parse(["eigen.test."]).unwrap();
    assert!(dotted_no_port.allows("eigen.test", 80));
    let plain = AllowList::parse(["eigen.test:8080"]).unwrap();
    assert!(plain.allows("eigen.test.", 8080));
    assert_eq!(
        AllowEntry::parse("eigen.test.").unwrap().host(),
        AllowEntry::parse("eigen.test").unwrap().host()
    );
}

// spec: OUT-275
#[test]
fn union_of_sources_counts_each_entry() {
    // [PL]: „beide Quellen werden vereinigt“ (Einlesen aus Schalter/Umgebung ist S1b; hier nur die Liste).
    let mut a = AllowList::parse(["eigen.test"]).unwrap();
    let b = AllowList::parse(["andere.test:8080", "EIGEN.test"]).unwrap();
    a.extend(b);
    assert!(a.allows("eigen.test", 443));
    assert!(a.allows("andere.test", 8080));
    assert!(!a.allows("andere.test", 80));
    assert!(!AllowList::new().allows("eigen.test", 80));
    assert!(AllowList::new().is_empty());
}

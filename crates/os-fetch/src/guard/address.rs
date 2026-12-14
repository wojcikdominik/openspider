//! Adressprüfung des Zielschutzes (OUT-275 „Gesperrte Adressen“ und Klärung 1, AGENT-020).
//!
//! Jede Adresse fällt in genau eine von drei Klassen:
//!
//! * [`AddressClass::Public`] – erlaubt.
//! * [`AddressClass::Private`] – gesperrt, aber für einen Hostnamen der Positivliste erreichbar: Loopback
//!   (`127.0.0.0/8`, `::1`), die privaten IPv4-Netze, CGNAT `100.64.0.0/10` außer `100.100.100.200` und
//!   Unique Local `fc00::/7` außer `fd00:ec2::254`.
//! * [`AddressClass::Blocked`] – immer gesperrt, auch für gelistete Hostnamen: Link-local, unspezifizierte
//!   Adressen, `0.0.0.0/8`, Broadcast, `192.0.0.0/24`, Site-local `fec0::/10`, das lokale NAT64-Präfix
//!   `64:ff9b:1::/48` und die Metadaten-Adressen `100.100.100.200` und `fd00:ec2::254`.
//!
//! Eine IPv6-Adresse, die eine IPv4-Adresse einbettet (IPv4-mapped `::ffff:0:0/96`, IPv4-kompatibel `::/96`,
//! NAT64 `64:ff9b::/96`, 6to4 `2002::/16`), wird nach der eingebetteten Adresse beurteilt; `::1` und `::`
//! zählen dabei als IPv6-Loopback bzw. unspezifiziert.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// Klasse einer Adresse für den Zielschutz.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AddressClass {
    /// Öffentlich: immer erlaubt.
    Public,
    /// Privat: gesperrt, für einen gelisteten Hostnamen erreichbar.
    Private,
    /// Immer gesperrt, auch für gelistete Hostnamen.
    Blocked,
}

impl AddressClass {
    /// Ob eine Verbindung zu einer Adresse dieser Klasse zulässig ist; `listed` = der Hostname der Anfrage
    /// steht (mit passendem Port) in der Positivliste.
    pub fn admits(self, listed: bool) -> bool {
        match self {
            AddressClass::Public => true,
            AddressClass::Private => listed,
            AddressClass::Blocked => false,
        }
    }
}

/// Klasse einer Adresse (reine Funktion, ohne Netz).
pub fn classify(ip: IpAddr) -> AddressClass {
    match ip {
        IpAddr::V4(v4) => classify_v4(v4),
        IpAddr::V6(v6) => classify_v6(v6),
    }
}

/// Ob die Adresse für einen nicht gelisteten Hostnamen gesperrt ist (Menge „Gesperrte Adressen“ in OUT-275,
/// gilt ebenso für AGENT-020).
pub fn is_blocked(ip: IpAddr) -> bool {
    classify(ip) != AddressClass::Public
}

/// Metadaten-Dienst außerhalb von Link-local (OUT-275).
const METADATA_V4: Ipv4Addr = Ipv4Addr::new(100, 100, 100, 200);
/// Metadaten-Dienst im Unique-Local-Bereich (OUT-275).
const METADATA_V6: Ipv6Addr = Ipv6Addr::new(0xfd00, 0x0ec2, 0, 0, 0, 0, 0, 0x0254);

fn classify_v4(ip: Ipv4Addr) -> AddressClass {
    let [a, b, c, _] = ip.octets();
    if ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_broadcast()
        || a == 0 // 0.0.0.0/8
        || (a == 192 && b == 0 && c == 0) // 192.0.0.0/24
        || ip == METADATA_V4
    {
        AddressClass::Blocked
    } else if ip.is_loopback() || ip.is_private() || (a == 100 && (64..128).contains(&b)) {
        // 127.0.0.0/8, 10/8, 172.16/12, 192.168/16, CGNAT 100.64.0.0/10
        AddressClass::Private
    } else {
        AddressClass::Public
    }
}

fn classify_v6(ip: Ipv6Addr) -> AddressClass {
    if ip.is_loopback() {
        return AddressClass::Private;
    }
    if ip.is_unspecified() {
        return AddressClass::Blocked;
    }
    if let Some(v4) = embedded_v4(ip) {
        return classify_v4(v4);
    }
    let seg = ip.segments();
    if (seg[0] & 0xffc0) == 0xfe80 // fe80::/10 link local
        || (seg[0] & 0xffc0) == 0xfec0 // fec0::/10 site local
        || (seg[0] == 0x0064 && seg[1] == 0xff9b && seg[2] == 0x0001) // 64:ff9b:1::/48 lokales NAT64
        || ip == METADATA_V6
    {
        AddressClass::Blocked
    } else if (seg[0] & 0xfe00) == 0xfc00 {
        // fc00::/7 unique local
        AddressClass::Private
    } else {
        AddressClass::Public
    }
}

/// Die in eine IPv6-Adresse eingebettete IPv4-Adresse, nach der sie beurteilt wird: IPv4-mapped
/// (`::ffff:0:0/96`), IPv4-kompatibel (`::/96`), NAT64 (`64:ff9b::/96`) und 6to4 (`2002::/16`).
pub fn embedded_v4(ip: Ipv6Addr) -> Option<Ipv4Addr> {
    let seg = ip.segments();
    let [.., a, b, c, d] = ip.octets();
    let low = Ipv4Addr::new(a, b, c, d);
    match seg {
        [0, 0, 0, 0, 0, 0xffff, ..] => Some(low), // ::ffff:0:0/96 IPv4-mapped
        [0, 0, 0, 0, 0, 0, ..] => Some(low),      // ::/96 IPv4-kompatibel
        [0x0064, 0xff9b, 0, 0, 0, 0, ..] => Some(low), // 64:ff9b::/96 NAT64
        [0x2002, high, low16, ..] => {
            // 2002::/16 6to4: die IPv4-Adresse steht in den Bits 16–47
            let [a, b] = high.to_be_bytes();
            let [c, d] = low16.to_be_bytes();
            Some(Ipv4Addr::new(a, b, c, d))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn class(ip: &str) -> AddressClass {
        classify(ip.parse().unwrap())
    }

    // spec: OUT-275
    // spec: AGENT-020
    // Tabellentest der Adressprüfung (reine Funktion, ohne Netz), Adressen genau nach dem Kriterium in OUT-275.
    #[test]
    fn address_table_of_the_target_protection() {
        for ip in [
            "127.0.0.1",
            "::1",
            "::ffff:127.0.0.1",
            "::127.0.0.1",
            "64:ff9b::7f00:1",
            "64:ff9b::a00:5",
            "64:ff9b:1::a00:5",
            "2002:7f00:1::",
            "10.0.0.5",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "100.100.100.200",
            "0.0.0.0",
            "0.1.2.3",
            "192.0.0.1",
            "fc00::1",
            "fd00:ec2::254",
            "fe80::1",
            "fec0::1",
        ] {
            assert!(is_blocked(ip.parse().unwrap()), "{ip} muss gesperrt sein");
        }
        for ip in ["8.8.8.8", "2606:4700::1111", "64:ff9b::808:808"] {
            assert!(!is_blocked(ip.parse().unwrap()), "{ip} muss erlaubt sein");
            assert_eq!(class(ip), AddressClass::Public, "{ip}");
        }
    }

    // spec: OUT-275
    // Klärung 1: was ein gelisteter Hostname erreichen darf (Klasse „privat“) und was immer gesperrt bleibt.
    #[test]
    fn three_classes_follow_clarification_one() {
        for ip in [
            // Loopback
            "127.0.0.1",
            "127.255.255.254",
            "::1",
            // private IPv4-Netze
            "10.0.0.5",
            "172.16.0.1",
            "172.31.255.255",
            "192.168.1.1",
            // CGNAT außer 100.100.100.200
            "100.64.0.1",
            "100.100.100.199",
            "100.100.100.201",
            "100.127.255.254",
            // Unique Local außer fd00:ec2::254
            "fc00::1",
            "fd00::1",
            "fd00:ec2::253",
            "fd00:ec2::255",
            // eingebettete Formen solcher IPv4-Adressen
            "::ffff:127.0.0.1",
            "::127.0.0.1",
            "64:ff9b::7f00:1",
            "64:ff9b::a00:5",
            "2002:7f00:1::",
            "::ffff:c0a8:101",
            "2002:6440:1::",
        ] {
            assert_eq!(class(ip), AddressClass::Private, "{ip}");
            assert!(AddressClass::Private.admits(true));
        }
        for ip in [
            // Link-local
            "169.254.169.254",
            "169.254.0.1",
            "fe80::1",
            "febf:ffff::1",
            // unspezifiziert, 0.0.0.0/8, Broadcast, 192.0.0.0/24
            "0.0.0.0",
            "::",
            "0.1.2.3",
            "0.255.255.255",
            "255.255.255.255",
            "192.0.0.1",
            "192.0.0.255",
            // Site-local, lokales NAT64
            "fec0::1",
            "feff:ffff::1",
            "64:ff9b:1::a00:5",
            "64:ff9b:1::808:808",
            // Metadaten-Adressen
            "100.100.100.200",
            "fd00:ec2::254",
            // jeweils auch eingebettet
            "64:ff9b::a9fe:a9fe",
            "::ffff:a9fe:a9fe",
            "::a9fe:a9fe",
            "2002:a9fe:a9fe::1",
            "::ffff:6464:64c8",
            "64:ff9b::6464:64c8",
            "2002:6464:64c8::",
            "::ffff:0.0.0.0",
            "64:ff9b::c000:1",
            "::ffff:255.255.255.255",
        ] {
            assert_eq!(class(ip), AddressClass::Blocked, "{ip}");
        }
        assert!(!AddressClass::Blocked.admits(true));
        assert!(!AddressClass::Private.admits(false));
        assert!(AddressClass::Public.admits(false));
        for ip in [
            "1.0.0.1",
            "100.63.255.255",
            "100.128.0.1",
            "192.0.1.1",
            "172.32.0.1",
            "::ffff:808:808",
            "::808:808",
            "2002:808:808::1",
            "64:ff9b::101:101",
            "2001:4860:4860::8888",
        ] {
            assert_eq!(class(ip), AddressClass::Public, "{ip}");
        }
    }
}

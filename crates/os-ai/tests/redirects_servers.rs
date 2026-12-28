//! Exporte des Redirect-Mappings in echten Webservern (08 AI-084). Läuft nur auf ausdrücklichen Aufruf (`--ignored`) in einer
//! Umgebung mit den Programmen, z. B. im Container des nächtlichen Laufs: `OS_TEST_HTTPD` und `OS_TEST_HTTPD_MODULES` (Ordner der
//! Module) bzw. `OS_TEST_NGINX`.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
use std::path::Path;
use std::process::{Child, Command};
use std::time::Duration;

use os_ai::tasks::redirects::export::{render, Entry, ExportFormat, ExportOptions, MAP_FROM};

const OLD: &str = "http://www.alt.test";
const NEW: &str = "https://www.neu.test";

/// Alter Aufruf und erwartetes Ziel.
fn samples() -> Vec<(&'static str, &'static str)> {
    vec![
        ("/", "/start"),
        ("/alt.html", "/neu.html"),
        ("/schuhe/", "/shoes/"),
        ("/schuhe/sneaker", "/shoes/sneaker?farbe=rot&groesse=42"),
        ("/suche?q=schuhe", "/shoes/"),
        ("/suche?q=blaue%20schuhe", "/shoes/blau"),
        ("/suche", "/search"),
        ("/%C3%BCber%20uns", "/%C3%BCber-uns"),
        ("/preis(alt)+$1.html", "/preis%20100%25"),
        ("/a.b/c", "/c$1"),
        ("/Preise", "/kosten"),
        ("/preise", "/tarife"),
        ("/Team", "/menschen"),
        ("/ordner/", "/gr%C3%B6%C3%9Fe"),
        ("/zurueck%5Cstrich", "/strich"),
    ]
}

fn entries() -> Vec<Entry> {
    samples()
        .into_iter()
        .map(|(from, to)| Entry {
            source: format!("{OLD}{from}"),
            target: format!("{NEW}{to}"),
        })
        .collect()
}

struct Server(Child);
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

async fn check(port: u16, status: u16, what: &str) {
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    let url = |path: &str| format!("http://127.0.0.1:{port}{path}");
    let mut up = false;
    for _ in 0..200 {
        if client.get(url("/ohne-regel")).send().await.is_ok() {
            up = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(up, "{what} startet nicht");
    for (from, to) in samples() {
        let answer = client.get(url(from)).send().await.unwrap();
        let location = answer
            .headers()
            .get("location")
            .map(|l| l.to_str().unwrap().to_string());
        assert_eq!(
            answer.status().as_u16(),
            status,
            "{what} {from}: {location:?}"
        );
        // `$` darf als `%24` ankommen, es ist dieselbe Adresse.
        let location = location.unwrap().replace("%24", "$");
        assert_eq!(location, format!("{NEW}{to}"), "{what} {from}");
    }
    let answer = client.get(url("/alt.html?utm_source=x")).send().await;
    let answer = answer.unwrap();
    assert_eq!(answer.status().as_u16(), status, "{what} mit Query-String");
    let location = answer.headers()["location"].to_str().unwrap();
    assert!(location.starts_with(&format!("{NEW}/neu.html")), "{what}");
    for other in [
        "/ohne-regel",
        "/alt.html/mehr",
        "/aXb/c",
        "/schuhe/stiefel",
        "/ordner/unbekannt",
        "/suche/unbekannt",
        "/team",
    ] {
        let answer = client.get(url(other)).send().await.unwrap();
        assert_eq!(answer.status().as_u16(), 404, "{what} {other}");
    }
}

fn text_of(format: ExportFormat, status_code: u16, extra: usize) -> String {
    let mut all = entries();
    all.extend((0..extra).map(|i| Entry {
        source: format!("{OLD}/fuell/{i}"),
        target: format!("{NEW}/f/{i}"),
    }));
    let options = ExportOptions {
        format,
        status_code,
        ..ExportOptions::default()
    };
    // Seiten des neuen Shops, die eine Regel nicht treffen darf.
    let known = [
        format!("{NEW}/schuhe/stiefel"),
        format!("{NEW}/alt.html/mehr"),
        format!("{NEW}/team"),
    ];
    render(&all, &options, known.iter().map(String::as_str)).text
}

fn run(program: &str, args: &[&str]) -> Server {
    Server(Command::new(program).args(args).spawn().unwrap())
}

// spec: AI-084
#[tokio::test]
#[ignore = "Manuell: AI-084 – Protokoll M4-Q02 (braucht Apache: OS_TEST_HTTPD, OS_TEST_HTTPD_MODULES)"]
async fn apache_loads_the_htaccess_and_redirects_as_mapped() {
    let program = std::env::var("OS_TEST_HTTPD").expect("OS_TEST_HTTPD");
    let modules = std::env::var("OS_TEST_HTTPD_MODULES").expect("OS_TEST_HTTPD_MODULES");
    for status in [301, 308] {
        let dir = tempdir();
        let root = dir.join("htdocs");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join(".htaccess"),
            text_of(ExportFormat::Htaccess, status, 0),
        )
        .unwrap();
        let port = free_port();
        let mut conf = format!(
            "ServerRoot \"{0}\"\nServerName 127.0.0.1\nListen 127.0.0.1:{port}\nPidFile \"{0}/httpd.pid\"\nErrorLog \"{0}/error.log\"\nDocumentRoot \"{1}\"\n<Directory \"{1}\">\nAllowOverride All\nRequire all granted\n</Directory>\n",
            dir.display(),
            root.display()
        );
        for (name, file) in [
            ("mpm_event_module", "mod_mpm_event.so"),
            ("unixd_module", "mod_unixd.so"),
            ("authz_core_module", "mod_authz_core.so"),
            ("alias_module", "mod_alias.so"),
            ("rewrite_module", "mod_rewrite.so"),
        ] {
            let path = Path::new(&modules).join(file);
            if path.exists() {
                conf.insert_str(0, &format!("LoadModule {name} \"{}\"\n", path.display()));
            }
        }
        let file = dir.join("httpd.conf");
        std::fs::write(&file, conf).unwrap();
        let file = file.to_str().unwrap();
        let _server = run(&program, &["-X", "-f", file]);
        check(port, status, "Apache").await;
    }
}

// spec: AI-084
#[tokio::test]
#[ignore = "Manuell: AI-084 – Protokoll M4-Q02 (braucht nginx: OS_TEST_NGINX)"]
async fn nginx_accepts_both_forms_and_redirects_as_mapped() {
    let program = std::env::var("OS_TEST_NGINX").expect("OS_TEST_NGINX");
    for (extra, status) in [(0, 301), (MAP_FROM, 308)] {
        let dir = tempdir();
        std::fs::create_dir_all(dir.join("html")).unwrap();
        std::fs::create_dir_all(dir.join("logs")).unwrap();
        let port = free_port();
        std::fs::write(
            dir.join("redirects.conf"),
            text_of(ExportFormat::Nginx, status, extra),
        )
        .unwrap();
        let include = format!("include \"{}/redirects.conf\";", dir.display());
        let (http, server) = if extra == 0 {
            (String::new(), include)
        } else {
            let line =
                format!("if ($openspider_redirect) {{ return {status} $openspider_redirect; }}");
            (include, line)
        };
        let file = dir.join("nginx.conf");
        std::fs::write(
            &file,
            format!(
                "daemon off;\nmaster_process off;\npid \"{0}/nginx.pid\";\nerror_log stderr;\nevents {{}}\nhttp {{\naccess_log off;\n{http}\nserver {{ listen 127.0.0.1:{port}; root \"{0}/html\"; {server}\n}}\n}}\n",
                dir.display()
            ),
        )
        .unwrap();
        let args = ["-p", dir.to_str().unwrap(), "-c", file.to_str().unwrap()];
        let tested = Command::new(&program)
            .args(args)
            .arg("-t")
            .status()
            .unwrap();
        assert!(tested.success(), "nginx -t");
        let _server = run(&program, &args);
        check(port, status, "nginx").await;
    }
}

fn tempdir() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "os-redirects-{}-{}",
        std::process::id(),
        free_port()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

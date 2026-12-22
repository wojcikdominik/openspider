//! Anbindung an ein evnxt-Konto (`docs/spec/12-evnxt.md`). [`client`] spricht den Vertrag aus Abschnitt F; der Ablauf
//! eines Uploads (EV-03) kommt als eigene Module dazu. Verlauf und Journal: `os_store::registry::evnxt`.

pub mod client;

pub use client::{EvnxtClient, EvnxtCredentials, EvnxtError, EvnxtKey};

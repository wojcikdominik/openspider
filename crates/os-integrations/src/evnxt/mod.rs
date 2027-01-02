//! Anbindung an ein evnxt-Konto (`docs/spec/12-evnxt.md`), gemeinsam für App, CLI und Aufgaben. Verlauf und Journal liegen
//! in `os_store::registry::evnxt`, die bereinigte Kopie baut `os_store::share`.
//!
//! * [`client`] spricht den Vertrag aus Abschnitt F, je Aufruf eine Anfrage.
//! * [`rules`] sagt, was sendbar ist, wohin und mit welchen Hinweisen (CLOUD-010, CLOUD-018).
//! * [`consent`] hält die Einwilligung (CLOUD-017).
//! * [`Evnxt`] führt den Vorgang: [`Evnxt::send`], [`Evnxt::resume`], [`Evnxt::discard`], Aufräumen ([`Evnxt::tidy`]) und
//!   die Abfrage gesendeter Uploads ([`Evnxt::watch`]).

pub mod client;
pub mod consent;
mod control;
mod error;
mod flow;
mod lock;
pub mod rules;
mod status;
mod transfer;

pub use client::{EvnxtClient, EvnxtCredentials, EvnxtError, EvnxtKey};
pub use consent::{ConsentSource, ConsentStore};
pub use control::{Control, FlowClock, Halt, HaltReason, Phase, SendStatus, SystemFlowClock};
pub use error::SendError;
pub use flow::{
    Discarded, Environment, Evnxt, EvnxtConnection, ResumeOrder, SendOrder, SendOutcome,
};
pub use rules::Confirmation;
pub use status::{openable_report, PollReport, Standing, WatchEnd};

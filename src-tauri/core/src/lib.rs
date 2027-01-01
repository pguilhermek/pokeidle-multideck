//! Lógica pura do app (sem Tauri/WebView2), para que `cargo test -p pokeidle-core`
//! rode em segundos e sem abrir janela.
pub mod captures;
pub mod diary;
pub mod faints;
pub mod forecast;
pub mod hunts;
pub mod logbook;
pub mod logfile;
pub mod parser;
pub mod planner;
pub mod popup;
pub mod watchdog;
pub mod process;
pub mod vote;

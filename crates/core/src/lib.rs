//! MailBridge core: local SMTP server, send queue (SQLite), providers.
//! Free of any UI or Tauri dependency so it can be tested on its own.

pub mod backend;
pub mod brevo;
pub mod mimeinfo;
pub mod engine;
pub mod export;
pub mod graph;
pub mod model;
pub mod oauth;
pub mod providers;
pub mod secrets;
pub mod smtp;
pub mod smtp_out;
pub mod store;
pub mod time;
pub mod tls;
pub mod trust;
pub mod worker;

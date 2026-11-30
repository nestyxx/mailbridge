//! MailBridge core: local SMTP server, send queue (SQLite), providers.
//! Free of any UI or Tauri dependency so it can be tested on its own.

pub mod mimeinfo;
pub mod model;
pub mod secrets;
pub mod smtp;
pub mod store;
pub mod tls;

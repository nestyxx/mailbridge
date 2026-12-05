//! Cœur de MailBridge : serveur SMTP local, file d'envoi (SQLite), fournisseurs.
//! Sans aucune dépendance à l'interface ni à Tauri, pour pouvoir être testé seul.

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

/** Mirrors of the Rust model (crates/core/src/model.rs and engine.rs). */

export type SmtpSecurity = "start_tls" | "implicit" | "none";
export type GraphSendMode = "own" | "send_as" | "on_behalf";

export type TransportConfig =
  | { kind: "smtp"; host: string; port: number; security: SmtpSecurity; username: string; secret_ref: string }
  | { kind: "brevo"; smtp_login: string; smtp_secret_ref: string; api_secret_ref: string | null }
  | { kind: "graph"; account_id: string; mailbox: string; mode: GraphSendMode };

export interface CopyConfig {
  account_id: string;
  mailbox: string;
}

export interface Profile {
  id: string;
  name: string;
  smtp_login: string;
  transport: TransportConfig;
  sender_email: string;
  sender_name: string | null;
  copy: CopyConfig | null;
  enabled: boolean;
  force_sender: boolean;
  bcc: string[];
  daily_limit: number | null;
}

export interface ProfileSecrets {
  smtp_password?: string;
  brevo_smtp_key?: string;
  brevo_api_key?: string;
}

export type TransportStatus = "queued" | "sending" | "sent" | "failed";
export type CopyStatus = "not_required" | "pending" | "copying" | "done" | "failed";

export interface MessageRecord {
  id: number;
  profile_id: string;
  received_at: number;
  mail_from: string;
  recipients: string[];
  subject: string;
  header_from: string;
  message_id: string;
  size: number;
  attachments: number;
  transport_status: TransportStatus;
  transport_attempts: number;
  transport_next_at: number;
  transport_error: string | null;
  provider_message_id: string | null;
  sent_at: number | null;
  copy_status: CopyStatus;
  copy_attempts: number;
  copy_next_at: number;
  copy_error: string | null;
  copied_at: number | null;
  provider_status: string | null;
}

export interface Settings {
  listen_587: boolean;
  listen_465: boolean;
  listen_25: boolean;
  listen_network: boolean;
  client_id: string;
  tenant: string;
  purge_days: number;
  port_submission: number;
  port_smtps: number;
  port_smtp: number;
  notify_failures: boolean;
  daily_summary: boolean;
  summary_hour: number;
}

export interface ImportReport {
  added: string[];
  skipped: string[];
  to_complete: string[];
}

export interface ListenerStatus {
  label: string;
  address: string | null;
  error: string | null;
}

export interface M365Data {
  client_id: string;
  tenant: string;
  address: string;
  display_name: string;
  upn: string;
  aliases: string[];
  mailboxes: string[];
}

export interface AccountView {
  account: { id: string; kind: string; label: string };
  m365: M365Data | null;
  connected: boolean;
}

export type ConnectState = { state: "pending" } | { state: "done"; account_id: string; address: string } | { state: "failed"; message: string };

export interface CaStatus {
  path: string;
  installed_user: boolean;
  installed_machine: boolean;
}

export interface CheckResult {
  label: string;
  ok: boolean;
  detail: string;
}

export interface NetworkInfo {
  hostname: string | null;
  addresses: string[];
}

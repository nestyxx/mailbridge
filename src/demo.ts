/**
 * Données de démonstration pour le navigateur (`npm run web`, puis ouvrir `/?demo`) : permettent de relire et de photographier l'interface
 * sans la coque Tauri. Tout est fictif (domaines example.test, noms inventés).
 */
import type { AccountView, CaStatus, ListenerStatus, MessageRecord, Profile, Settings } from "./types";

const NOW = Math.floor(Date.now() / 1000);

const profiles: Profile[] = [
  {
    id: "p1",
    name: "Factures clients",
    smtp_login: "contact@acme.example.test",
    transport: { kind: "brevo", smtp_login: "acme-smtp@example.test", smtp_secret_ref: "x", api_secret_ref: "y" },
    sender_email: "factures@acme.example.test",
    sender_name: "ACME Factures",
    copy: { account_id: "m1", mailbox: "compta@acme.example.test" },
    enabled: true,
    force_sender: false,
    bcc: [],
    daily_limit: null,
  },
  {
    id: "p2",
    name: "Devis (boîte partagée)",
    smtp_login: "devis@acme.example.test",
    transport: { kind: "graph", account_id: "m1", mailbox: "devis@acme.example.test", mode: "send_as" },
    sender_email: "devis@acme.example.test",
    sender_name: null,
    copy: null,
    enabled: true,
    force_sender: false,
    bcc: [],
    daily_limit: null,
  },
];

const base = { mail_from: "factures@acme.example.test", header_from: "factures@acme.example.test", message_id: "", transport_next_at: 0, copy_next_at: 0, provider_message_id: null, transport_error: null, copy_error: null, copied_at: null, provider_status: null };
const messages: MessageRecord[] = [
  { ...base, id: 6, profile_id: "p1", received_at: NOW - 90, recipients: ["client.durand@example.test"], subject: "Facture F-2026-0142", size: 184_320, attachments: 1, transport_status: "sent", transport_attempts: 1, sent_at: NOW - 80, copy_status: "pending", copy_attempts: 0 },
  { ...base, id: 5, profile_id: "p1", received_at: NOW - 3_600, recipients: ["achats@martin-sarl.example.test"], subject: "Facture F-2026-0141", size: 201_472, attachments: 1, transport_status: "sent", transport_attempts: 1, sent_at: NOW - 3_590, copy_status: "done", copy_attempts: 1, copied_at: NOW - 3_580, provider_status: "clicked" },
  { ...base, id: 4, profile_id: "p1", received_at: NOW - 7_200, recipients: ["compta@bernard.example.test"], subject: "Facture F-2026-0140", size: 176_000, attachments: 1, transport_status: "sent", transport_attempts: 1, sent_at: NOW - 7_190, copy_status: "failed", copy_attempts: 7, copy_error: "Accès refusé (ErrorAccessDenied). L’utilisateur connecté doit avoir accès à cette boîte.", provider_status: "opened" },
  { ...base, id: 3, profile_id: "p2", received_at: NOW - 86_400, mail_from: "devis@acme.example.test", header_from: "devis@acme.example.test", recipients: ["marie.petit@example.test"], subject: "Devis D-2026-0087", size: 98_304, attachments: 1, transport_status: "sent", transport_attempts: 1, sent_at: NOW - 86_390, copy_status: "not_required", copy_attempts: 0 },
  { ...base, id: 2, profile_id: "p1", received_at: NOW - 90_000, recipients: ["inconnu@example.test"], subject: "Relance F-2026-0098", size: 52_224, attachments: 0, transport_status: "failed", transport_attempts: 1, sent_at: null, copy_status: "pending", copy_attempts: 0, transport_error: "550 5.1.1 adresse destinataire inexistante" },
  { ...base, id: 1, profile_id: "p2", received_at: NOW - 172_800, mail_from: "devis@acme.example.test", header_from: "devis@acme.example.test", recipients: ["jean.lefevre@example.test"], subject: "Devis D-2026-0086", size: 91_136, attachments: 1, transport_status: "queued", transport_attempts: 2, transport_next_at: NOW + 600, sent_at: null, copy_status: "not_required", copy_attempts: 0, transport_error: "Microsoft 365 temporairement indisponible (503)" },
];

const accounts: AccountView[] = [
  {
    account: { id: "m1", kind: "m365", label: "Alex Exemple (alex@acme.example.test)" },
    m365: { client_id: "00000000-0000-0000-0000-000000000000", tenant: "acme.example.test", address: "alex@acme.example.test", display_name: "Alex Exemple", upn: "alex@acme.example.test", aliases: ["a.exemple@acme.example.test"], mailboxes: ["compta@acme.example.test", "devis@acme.example.test"] },
    connected: true,
  },
];

const settings: Settings = { listen_587: true, listen_465: true, listen_25: false, listen_network: false, client_id: "00000000-0000-0000-0000-000000000000", tenant: "organizations", purge_days: 90, port_submission: 587, port_smtps: 465, port_smtp: 25, notify_failures: true, daily_summary: true, summary_hour: 8 };
const listeners: ListenerStatus[] = [
  { label: "587 · STARTTLS", address: "127.0.0.1:587", error: null },
  { label: "465 · TLS", address: "127.0.0.1:465", error: null },
];
const ca: CaStatus = { path: "C:\\Users\\demo\\AppData\\Roaming\\io.github.mailbridge.app\\tls\\ca.pem", installed_user: true, installed_machine: false };
const diag = [
  "2026-01-15T09:12:03Z connexion de 127.0.0.1:50512 sur le port 587",
  "2026-01-15T09:12:03Z EHLO client=\"SAGE-PC\" tls=false",
  "2026-01-15T09:12:03Z STARTTLS demandé",
  "2026-01-15T09:12:03Z négociation STARTTLS réussie",
  "2026-01-15T09:12:03Z EHLO client=\"SAGE-PC\" tls=true",
  "2026-01-15T09:12:03Z AUTH PLAIN login=\"contact@acme.example.test\" result=ok",
  "2026-01-15T09:12:03Z MAIL FROM domain=acme.example.test size=184320",
  "2026-01-15T09:12:04Z DATA accepté taille=184320 en_file=6",
];

export function demoActif(): boolean {
  return typeof location !== "undefined" && new URLSearchParams(location.search).has("demo");
}

/** `/?demo=vide` : premier lancement (rien de configuré). `/?demo=profil` : un profil existe, pas encore de message. */
function etape(): string | null {
  return typeof location !== "undefined" ? new URLSearchParams(location.search).get("demo") : null;
}

export function demoAppel(commande: string): unknown {
  const debut = etape();
  switch (commande) {
    case "list_profiles":
      return debut === "vide" ? [] : debut === "profil" ? profiles.slice(0, 1) : profiles;
    case "list_messages":
      return debut === "vide" || debut === "profil" ? [] : messages;
    case "list_accounts":
      return debut === "vide" ? [] : accounts;
    case "get_settings":
      return settings;
    case "listeners":
      return listeners;
    case "ca_status":
      return ca;
    case "diag_lines":
      return diag;
    case "diag_enabled":
      return true;
    case "network_info":
      return { hostname: "poste-compta", addresses: ["192.168.1.20"] };
    case "test_transport":
      return [
        { label: "Brevo (SMTP)", ok: true, detail: "connexion et authentification réussies" },
        { label: "Archivage : compta@acme.example.test", ok: true, detail: "accès aux Éléments envoyés vérifié" },
      ];
    case "paused":
      return false;
    case "brevo_error":
      return null;
    case "last_login":
      return etape() === "profil" ? null : Math.floor(Date.now() / 1000) - 540;
    case "test_profile":
      return 5;
    case "local_password":
      return "k7Qm2xWvRt9PcHnB4sYe";
    default:
      return null;
  }
}

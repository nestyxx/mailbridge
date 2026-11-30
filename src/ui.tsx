import { useCallback, useEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { dansTauri } from "./api";
import { Icone } from "./icone";
import type { CopyStatus, TransportStatus } from "./types";

/** Colour of each module (menu entry, header rule): the palette of the other Arobase apps. */
export const ACCENTS: Record<string, string> = {
  historique: "#2563EB",
  profils: "#0D9488",
  comptes: "#7C3AED",
  reglages: "#64748B",
};

export function formatDate(secs: number | null): string {
  if (!secs) return "—";
  return new Date(secs * 1000).toLocaleString("fr-FR", { day: "2-digit", month: "2-digit", year: "2-digit", hour: "2-digit", minute: "2-digit" });
}

export function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} o`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(0)} Ko`;
  return `${(bytes / 1024 / 1024).toFixed(1)} Mo`;
}

const TRANSPORT: Record<TransportStatus, { label: string; cls: string }> = {
  queued: { label: "En attente", cls: "badge-attente" },
  sending: { label: "Envoi…", cls: "badge-attente" },
  sent: { label: "Envoyé", cls: "badge-ok" },
  failed: { label: "Échec", cls: "badge-erreur" },
};
const COPY: Record<CopyStatus, { label: string; cls: string }> = {
  not_required: { label: "—", cls: "" },
  pending: { label: "À archiver", cls: "badge-attente" },
  copying: { label: "Archivage…", cls: "badge-attente" },
  done: { label: "Archivé", cls: "badge-ok" },
  failed: { label: "Copie échouée", cls: "badge-erreur" },
};

export function TransportBadge({ status }: { status: TransportStatus }) {
  const s = TRANSPORT[status];
  return <span className={`badge ${s.cls}`}>{s.label}</span>;
}
export function CopyBadge({ status }: { status: CopyStatus }) {
  const s = COPY[status];
  return status === "not_required" ? <span className="text-slate">—</span> : <span className={`badge ${s.cls}`}>{s.label}</span>;
}

/** Delivery status reported by the provider (Brevo events), shown like in the Webgest: coloured dot and plain words. */
const DISTRIBUTION: Record<string, { label: string; cls: string }> = {
  accepted: { label: "Accepté", cls: "" },
  deferred: { label: "Différé", cls: "" },
  "soft bounce": { label: "Rebond temporaire", cls: "" },
  delivered: { label: "Distribué", cls: "point-ok" },
  opened: { label: "Lu", cls: "point-ok" },
  clicked: { label: "Lu, lien cliqué", cls: "point-ok" },
  "hard bounce": { label: "Rebond", cls: "point-erreur" },
  "invalid address": { label: "Adresse invalide", cls: "point-erreur" },
  blocked: { label: "Bloqué", cls: "point-erreur" },
  "marked as spam": { label: "Signalé comme spam", cls: "point-erreur" },
  unsubscribed: { label: "Désinscrit", cls: "" },
  error: { label: "Erreur", cls: "point-erreur" },
};
export function DistributionBadge({ status }: { status: string | null }) {
  if (!status) return <span className="text-slate">—</span>;
  const d = DISTRIBUTION[status] ?? { label: status, cls: "" };
  return (
    <span className={`inline-flex items-center gap-1.5 whitespace-nowrap text-xs ${d.cls === "point-erreur" ? "text-red-700" : d.cls === "point-ok" ? "text-mint-700" : "text-slate"}`}>
      <span className={`point ${d.cls}`} />
      {d.label}
    </span>
  );
}

/** Sticky page header: title with a short rule in the module colour, actions on the right. */
export function Titre({ children, module, actions }: { children: ReactNode; module: keyof typeof ACCENTS; actions?: ReactNode }) {
  return (
    <header className="entete-page" style={{ "--accent": ACCENTS[module] } as CSSProperties}>
      <h2>{children}</h2>
      <div className="flex items-center gap-2">{actions}</div>
    </header>
  );
}

/** Settings-style group: heading and content, separated from the next group by a light rule. */
export function Groupe({ titre, icone, children }: { titre: string; icone?: string; children: ReactNode }) {
  return (
    <section className="flex flex-col gap-3 border-b border-slate-100 pb-5 last:border-b-0">
      <h3 className="flex items-center gap-1.5 font-display text-sm font-semibold text-ink">
        {icone && <Icone nom={icone} className="text-[18px] text-slate" />}
        {titre}
      </h3>
      {children}
    </section>
  );
}

export function Champ({ label, aide, children }: { label: string; aide?: string; children: ReactNode }) {
  return (
    <label className="flex flex-col gap-1">
      <span className="text-xs text-slate">{label}</span>
      {children}
      {aide && <span className="text-xs text-slate">{aide}</span>}
    </label>
  );
}

export type Avis = { type: "ok" | "erreur"; texte: string } | null;

/** Inline message (confirmation or error). */
export function AvisBox({ avis }: { avis: Avis }) {
  if (!avis) return null;
  return (
    <p role="alert" className={`rounded-md p-3 text-sm ${avis.type === "ok" ? "border border-mint-700/40 bg-mint-50 text-ink" : "bg-red-50 text-red-700"}`}>
      {avis.texte}
    </p>
  );
}

/** Copy-to-clipboard button with a short "copied" confirmation. */
export function BoutonCopier({ valeur, libelle = "Copier" }: { valeur: string; libelle?: string }) {
  const [ok, setOk] = useState(false);
  return (
    <button
      type="button"
      className="btn-secondaire btn-petit"
      onClick={() => {
        void navigator.clipboard.writeText(valeur).then(() => {
          setOk(true);
          setTimeout(() => setOk(false), 1500);
        });
      }}
    >
      <Icone nom={ok ? "check" : "content_copy"} className="text-[16px]" />
      {ok ? "Copié" : libelle}
    </button>
  );
}

/** Runs `charger` now and then every `periodeMs`; returns the latest value and a manual refresh. */
export function usePolling<T>(charger: () => Promise<T>, periodeMs: number, deps: unknown[] = []): [T | null, () => void] {
  const [valeur, setValeur] = useState<T | null>(null);
  const ref = useRef(charger);
  ref.current = charger;
  const recharger = useCallback(() => {
    ref.current().then(setValeur, () => {});
  }, []);
  useEffect(() => {
    recharger();
    const t = setInterval(recharger, periodeMs);
    return () => clearInterval(t);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [periodeMs, recharger, ...deps]);
  return [valeur, recharger];
}

export function messageErreur(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : "Erreur inconnue";
}

/** Opens a link in the system browser (the Tauri opener plugin, restricted by the capabilities file). */
export function ouvrirLien(url: string): void {
  if (dansTauri()) void import("@tauri-apps/plugin-opener").then((m) => m.openUrl(url));
  else window.open(url, "_blank", "noopener");
}

/** "il y a 3 min" style relative time for the last Sage connection. */
export function ilYA(secs: number | null): string {
  if (!secs) return "jamais";
  const d = Math.max(0, Math.floor(Date.now() / 1000) - secs);
  if (d < 60) return "à l'instant";
  if (d < 3600) return `il y a ${Math.floor(d / 60)} min`;
  if (d < 86400) return `il y a ${Math.floor(d / 3600)} h`;
  return `il y a ${Math.floor(d / 86400)} j`;
}

/** Calls `fermer` when Escape is pressed (drawers, dialogs). */
export function useEchap(actif: boolean, fermer: () => void): void {
  useEffect(() => {
    if (!actif) return;
    const h = (e: KeyboardEvent) => e.key === "Escape" && fermer();
    window.addEventListener("keydown", h);
    return () => window.removeEventListener("keydown", h);
  }, [actif, fermer]);
}

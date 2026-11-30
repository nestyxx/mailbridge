import { Check, Copy } from "lucide-react";
import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import type { CopyStatus, TransportStatus } from "./types";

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
  return status === "not_required" ? <span className="text-[color:var(--color-doux)]">—</span> : <span className={`badge ${s.cls}`}>{s.label}</span>;
}

export function Titre({ children, actions }: { children: ReactNode; actions?: ReactNode }) {
  return (
    <div className="mb-4 flex items-center justify-between gap-3">
      <h1 className="titre-serif text-[28px] leading-tight">{children}</h1>
      <div className="flex items-center gap-2">{actions}</div>
    </div>
  );
}

export function Champ({ label, aide, children }: { label: string; aide?: string; children: ReactNode }) {
  return (
    <label className="flex flex-col gap-1">
      <span className="text-[12px] font-semibold text-[color:var(--color-doux)]">{label}</span>
      {children}
      {aide && <span className="text-[12px] text-[color:var(--color-doux)]">{aide}</span>}
    </label>
  );
}

export type Avis = { type: "ok" | "erreur"; texte: string } | null;

/** Short-lived message shown under a form or toolbar. */
export function AvisBox({ avis }: { avis: Avis }) {
  if (!avis) return null;
  return <p className={`badge ${avis.type === "ok" ? "badge-ok" : "badge-erreur"} !whitespace-normal !rounded-xl !px-3 !py-2 !text-[13px] !font-medium`}>{avis.texte}</p>;
}

/** Copy-to-clipboard button with a short "copied" confirmation. */
export function BoutonCopier({ valeur, libelle = "Copier" }: { valeur: string; libelle?: string }) {
  const [ok, setOk] = useState(false);
  return (
    <button
      className="bouton"
      onClick={() => {
        void navigator.clipboard.writeText(valeur).then(() => {
          setOk(true);
          setTimeout(() => setOk(false), 1500);
        });
      }}
    >
      {ok ? <Check size={14} /> : <Copy size={14} />}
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

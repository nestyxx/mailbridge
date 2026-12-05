import { Icone } from "./icone";
import type { MessageRecord } from "./types";
import { formatDate } from "./ui";

type Etat = "ok" | "erreur" | "attente" | "non";
interface Etape {
  libelle: string;
  etat: Etat;
  detail?: string;
}

const PROBLEMES = ["hard bounce", "invalid address", "blocked", "marked as spam", "error"];
const LIBELLE_PROBLEME: Record<string, string> = {
  "hard bounce": "Rebond",
  blocked: "Bloqué",
  "marked as spam": "Signalé comme spam",
  "invalid address": "Adresse invalide",
  error: "Erreur du fournisseur",
};

/** Étapes d'un message, d'après ses seuls champs : ce qui s'est passé, ce qui est en cours, ce qui n'est pas (encore) arrivé. */
export function etapes(m: MessageRecord, suiviBrevo: boolean): Etape[] {
  const statut = m.provider_status;
  const sorti = m.transport_status === "sent";
  const lu = statut === "opened" || statut === "clicked";
  const out: Etape[] = [{ libelle: "Reçu du logiciel", etat: "ok", detail: formatDate(m.received_at) }];
  out.push(
    sorti
      ? { libelle: "Envoyé au fournisseur", etat: "ok", detail: formatDate(m.sent_at) }
      : m.transport_status === "failed"
        ? { libelle: "Envoi impossible", etat: "erreur", detail: `${m.transport_attempts} tentative(s)` }
        : { libelle: m.transport_status === "sending" ? "Envoi en cours" : "En attente d'envoi", etat: "attente", detail: m.transport_attempts > 0 ? `${m.transport_attempts} tentative(s)` : undefined },
  );
  if (suiviBrevo || statut) {
    const probleme = statut !== null && PROBLEMES.includes(statut);
    out.push(
      probleme
        ? { libelle: LIBELLE_PROBLEME[statut] ?? "Problème", etat: "erreur" }
        : statut === "delivered" || lu
          ? { libelle: "Distribué", etat: "ok" }
          : { libelle: "Distribution", etat: sorti ? "attente" : "non", detail: sorti ? "pas encore confirmée" : undefined },
      { libelle: "Lu par le destinataire", etat: lu ? "ok" : "non" },
      { libelle: "Lien cliqué", etat: statut === "clicked" ? "ok" : "non" },
    );
  }
  if (m.copy_status !== "not_required" && m.transport_status !== "failed") {
    out.push(
      m.copy_status === "done"
        ? { libelle: "Copie dans les Éléments envoyés", etat: "ok", detail: formatDate(m.copied_at) }
        : m.copy_status === "failed"
          ? { libelle: "Copie non archivée", etat: "erreur" }
          : { libelle: "Copie dans les Éléments envoyés", etat: "attente", detail: "à venir" },
    );
  }
  return out;
}

const COULEUR: Record<Etat, string> = { ok: "var(--color-mint-700)", erreur: "var(--color-red-600, #E5484D)", attente: "var(--color-brand)", non: "var(--color-slate-200)" };

/** Chronologie verticale (« Parcours ») du détail d'un message. */
export function Parcours({ m, suiviBrevo }: { m: MessageRecord; suiviBrevo: boolean }) {
  const liste = etapes(m, suiviBrevo);
  return (
    <section className="flex flex-col gap-2 border-b border-slate-100 pb-4">
      <h4 className="flex items-center gap-1.5 font-display text-sm font-semibold text-ink">
        <Icone nom="timeline" className="text-[18px] text-slate" />
        Parcours
      </h4>
      <ol className="flex flex-col">
        {liste.map((e, i) => (
          <li key={e.libelle} className="flex gap-3">
            <span className="flex w-4 shrink-0 flex-col items-center">
              <span className="mt-1 h-3 w-3 shrink-0 rounded-full" style={{ background: e.etat === "non" ? "transparent" : COULEUR[e.etat], border: `2px solid ${COULEUR[e.etat]}` }} />
              {i < liste.length - 1 && <span className="w-px flex-1" style={{ background: "var(--color-slate-200)" }} />}
            </span>
            <span className={`pb-2.5 ${e.etat === "non" ? "text-slate" : ""}`}>
              <span className={e.etat === "erreur" ? "text-red-700" : ""}>{e.libelle}</span>
              {e.detail && <span className="ml-2 font-mono text-xs text-slate">{e.detail}</span>}
            </span>
          </li>
        ))}
      </ol>
    </section>
  );
}

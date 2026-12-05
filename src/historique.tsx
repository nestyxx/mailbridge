import { useEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { appeler } from "./api";
import { Parcours } from "./chronologie";
import { Demarrage } from "./demarrage";
import { Icone } from "./icone";
import type { MessageRecord, Profile } from "./types";
import { AvisBox, CopyBadge, DistributionBadge, formatDate, formatSize, messageErreur, ouvrirLien, Titre, TransportBadge, useEchap, usePolling, type Avis } from "./ui";

type Filtre = "tous" | "envoyes" | "attente" | "echecs" | "archiver";

const FILTRES: { id: Filtre; libelle: string; icone: string; accent: string; test: (m: MessageRecord, maintenant: number) => boolean }[] = [
  { id: "envoyes", libelle: "Envoyés (24 h)", icone: "mark_email_read", accent: "#059669", test: (m, now) => m.transport_status === "sent" && now - (m.sent_at ?? m.received_at) < 86_400 },
  { id: "attente", libelle: "En attente", icone: "schedule", accent: "#2563EB", test: (m) => m.transport_status === "queued" || m.transport_status === "sending" },
  { id: "archiver", libelle: "À archiver", icone: "inventory_2", accent: "#7C3AED", test: (m) => m.transport_status === "sent" && (m.copy_status === "pending" || m.copy_status === "copying") },
  { id: "echecs", libelle: "Échecs", icone: "error", accent: "#E11D48", test: (m) => m.transport_status === "failed" || (m.transport_status === "sent" && m.copy_status === "failed") },
];

type Periode = "" | "24h" | "7j" | "30j";
const PERIODES: { id: Periode; libelle: string; secondes: number }[] = [
  { id: "24h", libelle: "Dernières 24 h", secondes: 86_400 },
  { id: "7j", libelle: "7 derniers jours", secondes: 7 * 86_400 },
  { id: "30j", libelle: "30 derniers jours", secondes: 30 * 86_400 },
];

type Distrib = "" | "distribue" | "lu" | "clique" | "nonlu" | "probleme";
const PROBLEMES = ["soft bounce", "hard bounce", "invalid address", "blocked", "marked as spam", "error"];
const DISTRIBS: { id: Distrib; libelle: string; test: (s: string | null) => boolean }[] = [
  { id: "distribue", libelle: "Distribués (ou lus)", test: (s) => s === "delivered" || s === "opened" || s === "clicked" },
  { id: "lu", libelle: "Lus", test: (s) => s === "opened" || s === "clicked" },
  { id: "clique", libelle: "Lien cliqué", test: (s) => s === "clicked" },
  { id: "nonlu", libelle: "Distribués, pas lus", test: (s) => s === "delivered" },
  { id: "probleme", libelle: "Problèmes (rebond, bloqué…)", test: (s) => s !== null && PROBLEMES.includes(s) },
];

const CLE_DENSITE = "mailbridge.densite";

/** « a@x.fr » ou « a@x.fr +2 » */
function destinataires(m: MessageRecord): string {
  const [premier, ...reste] = m.recipients;
  return reste.length ? `${premier} +${reste.length}` : (premier ?? "—");
}

export function Historique({ allerA }: { allerA: (s: "profils" | "comptes" | "reglages") => void }) {
  const [filtre, setFiltre] = useState<Filtre>("tous");
  const [profilId, setProfilId] = useState("");
  const [texte, setTexte] = useState("");
  const [choisi, setChoisi] = useState<number | null>(null);
  const [avis, setAvis] = useState<Avis>(null);
  const [periode, setPeriode] = useState<Periode>("");
  const [distrib, setDistrib] = useState<Distrib>("");
  const [compact, setCompact] = useState(() => {
    try {
      return localStorage.getItem(CLE_DENSITE) === "compact";
    } catch {
      return false;
    }
  });
  const rechercheRef = useRef<HTMLInputElement>(null);

  const [profils] = usePolling(() => appeler<Profile[]>("list_profiles"), 10_000);
  const [erreurBrevo] = usePolling(() => appeler<string | null>("brevo_error"), 15_000);
  const [enPause, rechargerPause] = usePolling(() => appeler<boolean>("paused"), 3_000);
  const [messages, recharger] = usePolling(
    () => appeler<MessageRecord[]>("list_messages", { profileId: profilId || null, text: texte || null, limit: 500 }),
    3_000,
    [profilId, texte],
  );
  const nomProfil = (id: string) => profils?.find((p) => p.id === id)?.name ?? "(supprimé)";
  const detail = messages?.find((m) => m.id === choisi) ?? null;
  const profilDuDetail = detail ? profils?.find((p) => p.id === detail.profile_id) : undefined;
  useEchap(choisi !== null, () => setChoisi(null));
  const basculerDensite = () => {
    const suivant = !compact;
    setCompact(suivant);
    try {
      localStorage.setItem(CLE_DENSITE, suivant ? "compact" : "normal");
    } catch {
      /* stockage indisponible */
    }
  };

  const agir = async (commande: string, args: Record<string, unknown>, ok: string) => {
    try {
      await appeler(commande, args);
      setAvis({ type: "ok", texte: ok });
      recharger();
    } catch (e) {
      setAvis({ type: "erreur", texte: messageErreur(e) });
    }
  };
  const basculerPause = async (on: boolean) => {
    try {
      await appeler("set_paused", { on });
      rechargerPause();
    } catch (e) {
      setAvis({ type: "erreur", texte: messageErreur(e) });
    }
  };
  const copieAffichee = (m: MessageRecord) => (m.transport_status === "failed" ? "not_required" : m.copy_status);
  const maintenant = Math.floor(Date.now() / 1000);
  const py = compact ? "py-1" : "py-2";
  const actif = FILTRES.find((f) => f.id === filtre);
  const selDistrib = DISTRIBS.find((d) => d.id === distrib);
  const selPeriode = PERIODES.find((p) => p.id === periode);
  const visibles = messages?.filter((m) => (!actif || actif.test(m, maintenant)) && (!selPeriode || maintenant - m.received_at < selPeriode.secondes) && (!selDistrib || selDistrib.test(m.provider_status)));
  const filtresActifs = filtre !== "tous" || periode !== "" || distrib !== "" || texte !== "" || profilId !== "";
  const reinitialiser = () => {
    setFiltre("tous");
    setPeriode("");
    setDistrib("");
    setTexte("");
    setProfilId("");
  };

  // Clavier : « / » va à la recherche, les flèches (ou j / k) parcourent la liste et ouvrent le détail, Échap le ferme.
  const clavier = useRef({ liste: visibles, choisi });
  clavier.current = { liste: visibles, choisi };
  useEffect(() => {
    const touche = (e: KeyboardEvent) => {
      if (e.ctrlKey || e.metaKey || e.altKey) return;
      const t = e.target as HTMLElement | null;
      const saisie = t instanceof HTMLInputElement || t instanceof HTMLTextAreaElement || t instanceof HTMLSelectElement;
      if (e.key === "/" && !saisie) {
        e.preventDefault();
        rechercheRef.current?.focus();
        return;
      }
      if (saisie) {
        if (e.key === "Escape" && t === rechercheRef.current) rechercheRef.current?.blur();
        return;
      }
      if (!["ArrowDown", "ArrowUp", "j", "k"].includes(e.key)) return;
      const { liste, choisi: courant } = clavier.current;
      if (!liste || liste.length === 0) return;
      e.preventDefault();
      const i = liste.findIndex((m) => m.id === courant);
      const bas = e.key === "ArrowDown" || e.key === "j";
      const cible = i < 0 ? 0 : bas ? Math.min(i + 1, liste.length - 1) : Math.max(i - 1, 0);
      setChoisi(liste[cible].id);
      document.querySelector(`[data-message="${liste[cible].id}"]`)?.scrollIntoView({ block: "nearest" });
    };
    window.addEventListener("keydown", touche);
    return () => window.removeEventListener("keydown", touche);
  }, []);
  const enAttente = messages?.filter((m) => m.transport_status === "queued" || m.transport_status === "sending").length ?? 0;

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <Titre
        module="historique"
        actions={
          <>
            <button type="button" className={`btn-secondaire ${enPause ? "!border-brand !text-brand" : ""}`} onClick={() => void basculerPause(!enPause)} title={enPause ? "Reprendre l'envoi des messages en attente" : "Garder les messages en file sans les envoyer"}>
              <Icone nom={enPause ? "play_circle" : "pause_circle"} className="text-[18px]" />
              {enPause ? "Reprendre" : "Pause"}
            </button>
            <button type="button" className={`bouton-champ ${compact ? "!border-brand !text-brand" : ""}`} onClick={basculerDensite} aria-pressed={compact} title={compact ? "Affichage normal" : "Affichage compact"} aria-label="Affichage compact">
              <Icone nom={compact ? "density_medium" : "density_small"} className="text-[18px]" />
            </button>
            <button type="button" className="bouton-champ" onClick={recharger} title="Actualiser" aria-label="Actualiser">
              <Icone nom="refresh" className="text-[18px]" />
            </button>
            <button
              type="button"
              className="bouton-champ"
              title="Exporter l'historique en CSV"
              aria-label="Exporter l'historique en CSV"
              onClick={() =>
                appeler<string>("export_csv", { profileId: profilId || null, text: texte || null }).then(
                  (p) => setAvis({ type: "ok", texte: `Exporté : ${p}` }),
                  (e) => setAvis({ type: "erreur", texte: messageErreur(e) }),
                )
              }
            >
              <Icone nom="download" className="text-[18px]" />
            </button>
          </>
        }
      >
        Historique
      </Titre>

      {enPause && (
        <div role="status" className="mt-3 flex items-center gap-3 rounded-md bg-brand-50 p-3 text-sm">
          <Icone nom="pause_circle" className="text-[20px] text-brand" />
          <span className="flex-1">
            <b className="font-medium">Envois en pause.</b> Les messages reçus du logiciel sont acceptés et mis en file ({enAttente} en attente), mais rien ne part tant que la pause est active.
          </span>
          <button type="button" className="btn-primaire btn-petit shrink-0" onClick={() => void basculerPause(false)}>
            Reprendre
          </button>
        </div>
      )}

      {erreurBrevo && (
        <div role="alert" className="mt-3 flex items-start gap-3 rounded-md bg-red-50 p-3 text-sm text-red-700">
          <Icone nom="warning" className="mt-0.5 text-[18px]" />
          <span className="flex-1">
            <b className="font-medium">Statuts Brevo indisponibles.</b> {erreurBrevo}
          </span>
          {erreurBrevo.includes("authorised_ips") && (
            <button type="button" className="btn-secondaire btn-petit shrink-0" onClick={() => ouvrirLien("https://app.brevo.com/security/authorised_ips")}>
              <Icone nom="open_in_new" className="text-[16px]" />
              Ouvrir Brevo
            </button>
          )}
        </div>
      )}

      {profils !== null && messages !== null && messages.length === 0 && <Demarrage allerA={allerA} profils={profils} messages={messages} />}

      {messages && messages.length > 0 && (
        <div className="grid grid-cols-2 gap-2 pt-3 md:grid-cols-4">
          {FILTRES.map((f) => (
            <button key={f.id} type="button" className="tuile" aria-pressed={filtre === f.id} onClick={() => setFiltre(filtre === f.id ? "tous" : f.id)} style={{ "--accent": f.accent } as CSSProperties}>
              <span className="puce-icone">
                <Icone nom={f.icone} className="text-[18px]" />
              </span>
              <span>
                <span className="chiffre block">{messages.filter((m) => f.test(m, maintenant)).length}</span>
                <span className="block text-xs text-slate">{f.libelle}</span>
              </span>
            </button>
          ))}
        </div>
      )}

      {messages && messages.length > 0 && (
        <div className="flex flex-wrap items-center gap-2 pt-3">
          <select className="champ-fin" value={profilId} onChange={(e) => setProfilId(e.target.value)} aria-label="Profil">
            <option value="">Tous les profils</option>
            {profils?.map((p) => (
              <option key={p.id} value={p.id}>
                {p.name}
              </option>
            ))}
          </select>
          <select className="champ-fin" value={periode} onChange={(e) => setPeriode(e.target.value as Periode)} aria-label="Période">
            <option value="">Toute la période</option>
            {PERIODES.map((p) => (
              <option key={p.id} value={p.id}>
                {p.libelle}
              </option>
            ))}
          </select>
          <select className="champ-fin" value={distrib} onChange={(e) => setDistrib(e.target.value as Distrib)} aria-label="Distribution">
            <option value="">Toutes les distributions</option>
            {DISTRIBS.map((d) => (
              <option key={d.id} value={d.id}>
                {d.libelle}
              </option>
            ))}
          </select>
          <div className="relative min-w-[200px] flex-1">
            <Icone nom="search" className="pointer-events-none absolute left-2.5 top-1/2 -translate-y-1/2 text-[16px] text-slate" />
            <input ref={rechercheRef} type="search" className="champ-fin w-full !pl-8" placeholder="Rechercher (objet, destinataire, expéditeur)" title="Raccourci : /" value={texte} onChange={(e) => setTexte(e.target.value)} spellCheck={false} />
          </div>
        </div>
      )}
      {filtresActifs && messages && messages.length > 0 && (
        <p className="flex items-center gap-2 pt-2 text-xs text-slate">
          {visibles?.length ?? 0} message(s) sur {messages.length}
          <button type="button" className="text-brand underline-offset-2 hover:underline" onClick={reinitialiser}>
            Effacer les filtres
          </button>
        </p>
      )}
      {avis && (
        <div className="pt-3">
          <AvisBox avis={avis} />
        </div>
      )}

      <div className="min-h-0 flex-1 pt-3">
        {visibles && visibles.length === 0 ? (
          messages && messages.length > 0 ? (
            <div className="flex flex-col items-center gap-2 py-12 text-center">
              <span className="flex h-12 w-12 items-center justify-center rounded-full bg-slate-100 text-slate">
                <Icone nom="filter_alt_off" className="text-[24px]" />
              </span>
              <p className="text-sm font-medium text-ink">Aucun message ne correspond</p>
              <button type="button" className="btn-secondaire btn-petit" onClick={reinitialiser}>
                Effacer les filtres
              </button>
            </div>
          ) : null
        ) : (
          <table className="w-full table-fixed border-collapse text-left text-[13px]">
            <colgroup>
              <col className="w-[108px]" />
              <col className="w-[24%]" />
              <col />
              <col className="w-[72px]" />
              <col className="w-[104px]" />
              <col className="w-[128px]" />
            </colgroup>
            <thead className="text-xs text-slate">
              <tr>
                {["Date", "Destinataire", "Objet", "Envoi", "Copie", "Distribution"].map((h) => (
                  <th key={h} className={`border-b border-slate-200 px-2 font-medium ${compact ? "py-1" : "py-2"}`}>
                    {h}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {visibles?.map((m) => (
                <tr key={m.id} data-message={m.id} onClick={() => setChoisi(m.id)} className={`cursor-pointer border-b border-slate-100 transition-colors hover:bg-slate-50 ${choisi === m.id ? "bg-brand-50" : ""}`}>
                  <td className={`whitespace-nowrap px-2 ${py} font-mono text-xs`}>{formatDate(m.received_at)}</td>
                  <td className={`truncate px-2 ${py}`} title={m.recipients.join(", ")}>
                    {destinataires(m)}
                  </td>
                  <td className={`truncate px-2 ${py}`} title={m.subject}>
                    {m.subject || "(sans objet)"}
                  </td>
                  <td className={`px-2 ${py}`}>
                    <TransportBadge status={m.transport_status} />
                  </td>
                  <td className={`px-2 ${py}`}>
                    <CopyBadge status={copieAffichee(m)} />
                  </td>
                  <td className={`px-2 ${py}`}>
                    <DistributionBadge status={m.provider_status} />
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </div>

      {detail && (
        <>
          <div className="fixed inset-x-0 bottom-0 top-8 z-30 bg-black/15" onClick={() => setChoisi(null)} aria-hidden />
          <aside className="fixed bottom-0 right-0 top-8 z-40 flex w-[440px] max-w-full flex-col gap-4 overflow-y-auto border-l border-slate-200 bg-white p-5 text-[13px]" aria-label="Détail du message">
            <header className="flex items-start gap-3">
              <h3 className="flex-1 font-display text-base font-semibold leading-snug text-ink">{detail.subject || "(sans objet)"}</h3>
              <button type="button" className="bouton-rond" onClick={() => setChoisi(null)} aria-label="Fermer" title="Fermer (Échap)">
                <Icone nom="close" className="text-[20px]" />
              </button>
            </header>

            <Parcours m={detail} suiviBrevo={profilDuDetail?.transport.kind === "brevo" && !!profilDuDetail.transport.api_secret_ref} />

            <Section titre="Message" icone="mail">
              <Ligne k="Profil">{nomProfil(detail.profile_id)}</Ligne>
              <Ligne k="De">
                <span className="break-all">{detail.header_from || detail.mail_from}</span>
              </Ligne>
              <Ligne k="À">
                <span className="break-all">{detail.recipients.join(", ")}</span>
              </Ligne>
              <Ligne k="Reçu">
                <span className="font-mono text-xs">{formatDate(detail.received_at)}</span>
              </Ligne>
              <Ligne k="Taille">
                {formatSize(detail.size)} · {detail.attachments} pièce(s) jointe(s)
              </Ligne>
              <Ligne k="Message-ID">
                <span className="break-all font-mono text-xs">{detail.message_id || "—"}</span>
              </Ligne>
            </Section>

            <Section titre="Envoi" icone="send">
              <Ligne k="Statut">
                <TransportBadge status={detail.transport_status} /> <span className="text-slate">{detail.transport_attempts} tentative(s)</span>
              </Ligne>
              {detail.sent_at && (
                <Ligne k="Envoyé">
                  <span className="font-mono text-xs">{formatDate(detail.sent_at)}</span>
                </Ligne>
              )}
              {detail.transport_status === "queued" && detail.transport_attempts > 0 && (
                <Ligne k="Prochain essai">
                  <span className="font-mono text-xs">{formatDate(detail.transport_next_at)}</span>
                </Ligne>
              )}
              {detail.provider_status && (
                <Ligne k="Distribution">
                  <DistributionBadge status={detail.provider_status} />
                </Ligne>
              )}
              {detail.transport_error && <p className="rounded-md bg-red-50 p-3 text-red-700">{detail.transport_error}</p>}
            </Section>

            {detail.copy_status !== "not_required" && (
              <Section titre="Archivage Exchange" icone="inventory_2">
                <Ligne k="Statut">
                  <CopyBadge status={copieAffichee(detail)} />
                </Ligne>
                {detail.copied_at && (
                  <Ligne k="Archivé">
                    <span className="font-mono text-xs">{formatDate(detail.copied_at)}</span>
                  </Ligne>
                )}
                {detail.copy_error && <p className="rounded-md bg-red-50 p-3 text-red-700">{detail.copy_error}</p>}
              </Section>
            )}

            <div className="mt-auto flex flex-col gap-2 border-t border-slate-100 pt-4">
              <button
                type="button"
                className="btn-secondaire"
                onClick={() => {
                  if (window.confirm("Renvoyer ce message au destinataire ? Il le recevra une nouvelle fois.")) void agir("resend", { id: detail.id }, "Message remis en file d'envoi.");
                }}
              >
                <Icone nom="send" className="text-[18px]" />
                Renvoyer au destinataire
              </button>
              <button
                type="button"
                className="btn-secondaire"
                disabled={detail.transport_status !== "sent" || detail.copy_status === "not_required" || detail.copy_status === "copying"}
                onClick={() => void agir("redo_copy", { id: detail.id }, "Copie remise en file. Le message n'est pas renvoyé.")}
              >
                <Icone nom="restart_alt" className="text-[18px]" />
                Refaire seulement la copie
              </button>
              <div className="grid grid-cols-2 gap-2">
                <button
                  type="button"
                  className="btn-secondaire"
                  onClick={() =>
                    appeler<string>("save_eml", { id: detail.id }).then(
                      (p) => setAvis({ type: "ok", texte: `Message enregistré : ${p}` }),
                      (e) => setAvis({ type: "erreur", texte: messageErreur(e) }),
                    )
                  }
                >
                  <Icone nom="download" className="text-[18px]" />
                  Enregistrer .eml
                </button>
                {profilDuDetail?.transport.kind === "brevo" && profilDuDetail.transport.api_secret_ref ? (
                  <button type="button" className="btn-secondaire" onClick={() => void agir("brevo_status", { id: detail.id }, "Statut Brevo actualisé.")}>
                    <Icone nom="sync" className="text-[18px]" />
                    Statut Brevo
                  </button>
                ) : (
                  <span />
                )}
              </div>
            </div>
          </aside>
        </>
      )}
    </div>
  );
}

function Section({ titre, icone, children }: { titre: string; icone: string; children: ReactNode }) {
  return (
    <section className="flex flex-col gap-2 border-b border-slate-100 pb-4 last:border-b-0">
      <h4 className="flex items-center gap-1.5 font-display text-sm font-semibold text-ink">
        <Icone nom={icone} className="text-[18px] text-slate" />
        {titre}
      </h4>
      <dl className="grid grid-cols-[110px_1fr] items-baseline gap-x-2 gap-y-1.5">{children}</dl>
    </section>
  );
}

function Ligne({ k, children }: { k: string; children: ReactNode }) {
  return (
    <>
      <dt className="text-slate">{k}</dt>
      <dd>{children}</dd>
    </>
  );
}

import { useState, type CSSProperties } from "react";
import { appeler } from "./api";
import { Icone } from "./icone";
import type { MessageRecord, Profile } from "./types";
import { AvisBox, CopyBadge, formatDate, formatSize, messageErreur, ouvrirLien, Titre, TransportBadge, usePolling, type Avis } from "./ui";

type Filtre = "tous" | "envoyes" | "attente" | "echecs" | "archiver";

const FILTRES: { id: Filtre; libelle: string; icone: string; accent: string; test: (m: MessageRecord, maintenant: number) => boolean }[] = [
  { id: "envoyes", libelle: "Envoyés (24 h)", icone: "mark_email_read", accent: "#059669", test: (m, now) => m.transport_status === "sent" && now - (m.sent_at ?? m.received_at) < 86_400 },
  { id: "attente", libelle: "En attente", icone: "schedule", accent: "#2563EB", test: (m) => m.transport_status === "queued" || m.transport_status === "sending" },
  { id: "archiver", libelle: "À archiver", icone: "inventory_2", accent: "#7C3AED", test: (m) => m.transport_status === "sent" && (m.copy_status === "pending" || m.copy_status === "copying") },
  { id: "echecs", libelle: "Échecs", icone: "error", accent: "#E11D48", test: (m) => m.transport_status === "failed" || (m.transport_status === "sent" && m.copy_status === "failed") },
];

export function Historique({ allerA }: { allerA: (s: "profils" | "comptes" | "reglages") => void }) {
  const [filtre, setFiltre] = useState<Filtre>("tous");
  const [profilId, setProfilId] = useState("");
  const [texte, setTexte] = useState("");
  const [choisi, setChoisi] = useState<number | null>(null);
  const [avis, setAvis] = useState<Avis>(null);

  const [profils] = usePolling(() => appeler<Profile[]>("list_profiles"), 10_000);
  const [erreurBrevo] = usePolling(() => appeler<string | null>("brevo_error"), 15_000);
  const [messages, recharger] = usePolling(
    () => appeler<MessageRecord[]>("list_messages", { profileId: profilId || null, text: texte || null, limit: 500 }),
    3_000,
    [profilId, texte],
  );
  const nomProfil = (id: string) => profils?.find((p) => p.id === id)?.name ?? "(supprimé)";
  const detail = messages?.find((m) => m.id === choisi) ?? null;
  const profilDuDetail = detail ? profils?.find((p) => p.id === detail.profile_id) : undefined;

  const agir = async (commande: string, args: Record<string, unknown>, ok: string) => {
    try {
      await appeler(commande, args);
      setAvis({ type: "ok", texte: ok });
      recharger();
    } catch (e) {
      setAvis({ type: "erreur", texte: messageErreur(e) });
    }
  };
  const copieAffichee = (m: MessageRecord) => (m.transport_status === "failed" ? "not_required" : m.copy_status);
  const maintenant = Math.floor(Date.now() / 1000);
  const actif = FILTRES.find((f) => f.id === filtre);
  const visibles = actif ? messages?.filter((m) => actif.test(m, maintenant)) : messages;
  const aucunProfil = profils !== null && profils.length === 0;

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <Titre
        module="historique"
        actions={
          <>
            <button type="button" className="bouton-champ" onClick={recharger} title="Actualiser" aria-label="Actualiser">
              <Icone nom="refresh" className="text-[18px]" />
            </button>
            <button
              type="button"
              className="btn-secondaire"
              onClick={() =>
                appeler<string>("export_csv", { profileId: profilId || null, text: texte || null }).then(
                  (p) => setAvis({ type: "ok", texte: `Exporté : ${p}` }),
                  (e) => setAvis({ type: "erreur", texte: messageErreur(e) }),
                )
              }
            >
              <Icone nom="download" className="text-[18px]" />
              Exporter en CSV
            </button>
          </>
        }
      >
        Historique
      </Titre>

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

      {aucunProfil && (
        <section className="mt-3 flex flex-col gap-3 rounded-md border border-slate-200 p-4">
          <h3 className="font-display text-sm font-semibold text-ink">Pour commencer</h3>
          <ol className="flex flex-col gap-2 text-sm">
            {[
              ["account_circle", "Connectez votre compte Microsoft 365 (facultatif, pour l'envoi par Microsoft 365 ou l'archivage dans les Éléments envoyés).", "comptes" as const, "Comptes"],
              ["alternate_email", "Créez un profil d'envoi : un identifiant local, un moyen d'envoi (Brevo, Microsoft 365, SMTP), l'archivage éventuel.", "profils" as const, "Profils d'envoi"],
              ["tune", "Dans Sage 50, saisissez les valeurs affichées dans le profil : serveur 127.0.0.1, port 587, identifiant et mot de passe local.", "profils" as const, "Voir les valeurs"],
            ].map(([icone, texte, cible, bouton], i) => (
              <li key={i} className="flex items-center gap-3">
                <span className="flex h-7 w-7 shrink-0 items-center justify-center rounded-full bg-brand-50 font-display text-xs font-semibold text-brand">{i + 1}</span>
                <span className="flex-1 text-slate">{texte}</span>
                <button type="button" className="btn-secondaire btn-petit shrink-0" onClick={() => allerA(cible as "profils" | "comptes")}>
                  <Icone nom={icone as string} className="text-[16px]" />
                  {bouton as string}
                </button>
              </li>
            ))}
          </ol>
        </section>
      )}

      {messages && messages.length > 0 && (
        <div className="grid grid-cols-2 gap-2 pt-3 lg:grid-cols-4">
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

      <div className="flex flex-wrap items-center gap-2 pt-3">
        <select className="champ-fin" value={profilId} onChange={(e) => setProfilId(e.target.value)} aria-label="Profil">
          <option value="">Tous les profils</option>
          {profils?.map((p) => (
            <option key={p.id} value={p.id}>
              {p.name}
            </option>
          ))}
        </select>
        <div className="relative">
          <Icone nom="search" className="pointer-events-none absolute left-2.5 top-1/2 -translate-y-1/2 text-[16px] text-slate" />
          <input type="search" className="champ-fin w-[300px] !pl-8" placeholder="Rechercher (objet, destinataire, expéditeur)" value={texte} onChange={(e) => setTexte(e.target.value)} spellCheck={false} />
        </div>
      </div>
      {avis && (
        <div className="pt-3">
          <AvisBox avis={avis} />
        </div>
      )}

      <div className="flex min-h-0 flex-1 gap-5 pt-3">
        <div className="min-w-0 flex-1 overflow-x-auto">
          {visibles && visibles.length === 0 ? (
            <p className="py-10 text-center text-sm text-slate">{messages && messages.length > 0 ? "Aucun message ne correspond à ce filtre." : "Aucun message pour l'instant. Configurez Sage sur un profil pour envoyer un premier e-mail."}</p>
          ) : (
            <table className="w-full border-collapse text-left text-[13px]">
              <thead className="text-xs text-slate">
                <tr>
                  {["Date", "Profil", "Destinataires", "Objet", "Taille", "Envoi", "Copie"].map((h) => (
                    <th key={h} className="border-b border-slate-200 px-2 py-2 font-medium">
                      {h}
                    </th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {visibles?.map((m) => (
                  <tr key={m.id} onClick={() => setChoisi(m.id)} className={`cursor-pointer border-b border-slate-100 transition-colors hover:bg-slate-50 ${choisi === m.id ? "bg-brand-50" : ""}`}>
                    <td className="whitespace-nowrap px-2 py-2 font-mono text-xs">{formatDate(m.received_at)}</td>
                    <td className="px-2 py-2">{nomProfil(m.profile_id)}</td>
                    <td className="max-w-[190px] truncate px-2 py-2">{m.recipients.join(", ")}</td>
                    <td className="max-w-[240px] truncate px-2 py-2">{m.subject || "(sans objet)"}</td>
                    <td className="whitespace-nowrap px-2 py-2 font-mono text-xs">{formatSize(m.size)}</td>
                    <td className="px-2 py-2">
                      <TransportBadge status={m.transport_status} />
                    </td>
                    <td className="px-2 py-2">
                      <CopyBadge status={copieAffichee(m)} />
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </div>

        {detail && (
          <aside className="flex w-[300px] shrink-0 flex-col gap-3 border-l border-slate-100 pl-5 text-[13px]" aria-label="Détail du message">
            <h3 className="font-display text-base font-semibold leading-snug text-ink">{detail.subject || "(sans objet)"}</h3>
            <dl className="grid grid-cols-[112px_1fr] gap-x-2 gap-y-1.5">
              <dt className="text-slate">Profil</dt>
              <dd>{nomProfil(detail.profile_id)}</dd>
              <dt className="text-slate">De</dt>
              <dd className="break-all">{detail.header_from || detail.mail_from}</dd>
              <dt className="text-slate">À</dt>
              <dd className="break-all">{detail.recipients.join(", ")}</dd>
              <dt className="text-slate">Reçu</dt>
              <dd className="font-mono text-xs">{formatDate(detail.received_at)}</dd>
              <dt className="text-slate">Pièces jointes</dt>
              <dd>{detail.attachments}</dd>
              <dt className="text-slate">Message-ID</dt>
              <dd className="break-all font-mono text-xs">{detail.message_id || "—"}</dd>
              <dt className="text-slate">Envoi</dt>
              <dd>
                <TransportBadge status={detail.transport_status} /> <span className="text-slate">{detail.transport_attempts} tentative(s)</span>
              </dd>
              {detail.sent_at && (
                <>
                  <dt className="text-slate">Envoyé</dt>
                  <dd className="font-mono text-xs">{formatDate(detail.sent_at)}</dd>
                </>
              )}
              {detail.transport_status === "queued" && detail.transport_attempts > 0 && (
                <>
                  <dt className="text-slate">Prochain essai</dt>
                  <dd className="font-mono text-xs">{formatDate(detail.transport_next_at)}</dd>
                </>
              )}
              <dt className="text-slate">Copie</dt>
              <dd>
                <CopyBadge status={copieAffichee(detail)} />
              </dd>
              {detail.copied_at && (
                <>
                  <dt className="text-slate">Archivé</dt>
                  <dd className="font-mono text-xs">{formatDate(detail.copied_at)}</dd>
                </>
              )}
              {detail.provider_status && (
                <>
                  <dt className="text-slate">Statut Brevo</dt>
                  <dd>{detail.provider_status}</dd>
                </>
              )}
            </dl>
            {detail.transport_error && <p className="rounded-md bg-red-50 p-3 text-red-700">Envoi : {detail.transport_error}</p>}
            {detail.copy_error && <p className="rounded-md bg-red-50 p-3 text-red-700">Copie : {detail.copy_error}</p>}
            <div className="flex flex-col gap-2 pt-1">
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
                Enregistrer le .eml
              </button>
              {profilDuDetail?.transport.kind === "brevo" && profilDuDetail.transport.api_secret_ref && (
                <button type="button" className="btn-secondaire" onClick={() => void agir("brevo_status", { id: detail.id }, "Statut Brevo actualisé.")}>
                  <Icone nom="sync" className="text-[18px]" />
                  Actualiser le statut Brevo
                </button>
              )}
            </div>
          </aside>
        )}
      </div>
    </div>
  );
}

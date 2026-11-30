import { useState } from "react";
import { appeler } from "./api";
import { Icone } from "./icone";
import type { MessageRecord, Profile } from "./types";
import { AvisBox, CopyBadge, formatDate, formatSize, messageErreur, Titre, TransportBadge, usePolling, type Avis } from "./ui";

export function Historique() {
  const [profilId, setProfilId] = useState("");
  const [texte, setTexte] = useState("");
  const [choisi, setChoisi] = useState<number | null>(null);
  const [avis, setAvis] = useState<Avis>(null);

  const [profils] = usePolling(() => appeler<Profile[]>("list_profiles"), 10_000);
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
        <div className="min-w-0 flex-1">
          {messages && messages.length === 0 ? (
            <p className="py-10 text-center text-sm text-slate">Aucun message pour l'instant. Configurez Sage sur un profil pour envoyer un premier e-mail.</p>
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
                {messages?.map((m) => (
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
          <aside className="flex w-[320px] shrink-0 flex-col gap-3 border-l border-slate-100 pl-5 text-[13px]" aria-label="Détail du message">
            <h3 className="font-display text-base font-semibold leading-snug text-ink">{detail.subject || "(sans objet)"}</h3>
            <dl className="grid grid-cols-[96px_1fr] gap-x-2 gap-y-1.5">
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

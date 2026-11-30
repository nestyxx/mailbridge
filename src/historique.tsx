import { Download, RefreshCw, RotateCcw, Send } from "lucide-react";
import { useState } from "react";
import { appeler } from "./api";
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

  return (
    <div className="flex h-full flex-col">
      <Titre
        actions={
          <>
            <button className="bouton" onClick={recharger} title="Actualiser">
              <RefreshCw size={14} />
            </button>
            <button
              className="bouton"
              onClick={() =>
                appeler<string>("export_csv", { profileId: profilId || null, text: texte || null }).then(
                  (p) => setAvis({ type: "ok", texte: `Exporté : ${p}` }),
                  (e) => setAvis({ type: "erreur", texte: messageErreur(e) }),
                )
              }
            >
              <Download size={14} />
              Exporter en CSV
            </button>
          </>
        }
      >
        Historique
      </Titre>

      <div className="mb-3 flex flex-wrap items-center gap-2">
        <select className="champ" value={profilId} onChange={(e) => setProfilId(e.target.value)} aria-label="Profil">
          <option value="">Tous les profils</option>
          {profils?.map((p) => (
            <option key={p.id} value={p.id}>
              {p.name}
            </option>
          ))}
        </select>
        <input className="champ w-[280px]" placeholder="Rechercher (objet, destinataire, expéditeur)" value={texte} onChange={(e) => setTexte(e.target.value)} />
        <AvisBox avis={avis} />
      </div>

      <div className="flex min-h-0 flex-1 gap-3">
        <div className="min-w-0 flex-1 overflow-auto rounded-xl border border-[color:var(--color-ligne)]">
          {messages && messages.length === 0 ? (
            <p className="p-6 text-center text-[color:var(--color-doux)]">Aucun message pour l’instant. Configurez Sage sur un profil pour envoyer un premier e-mail.</p>
          ) : (
            <table className="w-full border-collapse text-left text-[13px]">
              <thead className="sticky top-0 bg-[color:var(--color-carte)] text-[12px] text-[color:var(--color-doux)]">
                <tr>
                  {["Date", "Profil", "Destinataires", "Objet", "Taille", "Envoi", "Copie"].map((h) => (
                    <th key={h} className="border-b border-[color:var(--color-ligne)] px-3 py-2 font-semibold">
                      {h}
                    </th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {messages?.map((m) => (
                  <tr key={m.id} onClick={() => setChoisi(m.id)} className={`cursor-pointer border-b border-[color:var(--color-ligne)] hover:bg-[color:var(--color-accent-doux)] ${choisi === m.id ? "bg-[color:var(--color-accent-doux)]" : ""}`}>
                    <td className="whitespace-nowrap px-3 py-2">{formatDate(m.received_at)}</td>
                    <td className="px-3 py-2">{nomProfil(m.profile_id)}</td>
                    <td className="max-w-[200px] truncate px-3 py-2">{m.recipients.join(", ")}</td>
                    <td className="max-w-[260px] truncate px-3 py-2">{m.subject || "(sans objet)"}</td>
                    <td className="whitespace-nowrap px-3 py-2">{formatSize(m.size)}</td>
                    <td className="px-3 py-2">
                      <TransportBadge status={m.transport_status} />
                    </td>
                    <td className="px-3 py-2">
                      <CopyBadge status={m.transport_status === "failed" ? "not_required" : m.copy_status} />
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </div>

        {detail && (
          <aside className="carte-info apparait flex w-[340px] shrink-0 flex-col gap-3 overflow-auto p-4 text-[13px]" aria-label="Détail du message">
            <h2 className="titre-serif text-[20px] leading-tight">{detail.subject || "(sans objet)"}</h2>
            <dl className="grid grid-cols-[100px_1fr] gap-x-2 gap-y-1">
              <dt className="text-[color:var(--color-doux)]">Profil</dt>
              <dd>{nomProfil(detail.profile_id)}</dd>
              <dt className="text-[color:var(--color-doux)]">De</dt>
              <dd className="break-all">{detail.header_from || detail.mail_from}</dd>
              <dt className="text-[color:var(--color-doux)]">À</dt>
              <dd className="break-all">{detail.recipients.join(", ")}</dd>
              <dt className="text-[color:var(--color-doux)]">Reçu</dt>
              <dd>{formatDate(detail.received_at)}</dd>
              <dt className="text-[color:var(--color-doux)]">Pièces jointes</dt>
              <dd>{detail.attachments}</dd>
              <dt className="text-[color:var(--color-doux)]">Envoi</dt>
              <dd>
                <TransportBadge status={detail.transport_status} /> <span className="text-[color:var(--color-doux)]">{detail.transport_attempts} tentative(s)</span>
              </dd>
              {detail.sent_at && (
                <>
                  <dt className="text-[color:var(--color-doux)]">Envoyé</dt>
                  <dd>{formatDate(detail.sent_at)}</dd>
                </>
              )}
              {detail.transport_status === "queued" && detail.transport_attempts > 0 && (
                <>
                  <dt className="text-[color:var(--color-doux)]">Prochain essai</dt>
                  <dd>{formatDate(detail.transport_next_at)}</dd>
                </>
              )}
              <dt className="text-[color:var(--color-doux)]">Copie</dt>
              <dd>
                <CopyBadge status={detail.transport_status === "failed" ? "not_required" : detail.copy_status} />
              </dd>
              {detail.copied_at && (
                <>
                  <dt className="text-[color:var(--color-doux)]">Archivé</dt>
                  <dd>{formatDate(detail.copied_at)}</dd>
                </>
              )}
              {detail.provider_status && (
                <>
                  <dt className="text-[color:var(--color-doux)]">Statut Brevo</dt>
                  <dd>{detail.provider_status}</dd>
                </>
              )}
            </dl>
            {detail.transport_error && <p className="badge badge-erreur !whitespace-normal !rounded-xl !px-3 !py-2">Envoi : {detail.transport_error}</p>}
            {detail.copy_error && <p className="badge badge-erreur !whitespace-normal !rounded-xl !px-3 !py-2">Copie : {detail.copy_error}</p>}
            <div className="mt-1 flex flex-col gap-2">
              <button
                className="bouton"
                onClick={() => {
                  if (window.confirm("Renvoyer ce message au destinataire ? Il le recevra une nouvelle fois.")) void agir("resend", { id: detail.id }, "Message remis en file d’envoi.");
                }}
              >
                <Send size={14} />
                Renvoyer au destinataire
              </button>
              <button className="bouton" disabled={detail.transport_status !== "sent" || detail.copy_status === "not_required" || detail.copy_status === "copying"} onClick={() => void agir("redo_copy", { id: detail.id }, "Copie remise en file. Le message n’est pas renvoyé.")}>
                <RotateCcw size={14} />
                Refaire seulement la copie
              </button>
              {profilDuDetail?.transport.kind === "brevo" && profilDuDetail.transport.api_secret_ref && (
                <button className="bouton" onClick={() => void agir("brevo_status", { id: detail.id }, "Statut Brevo actualisé.")}>
                  <RefreshCw size={14} />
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

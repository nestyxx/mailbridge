import { useEffect, useState } from "react";
import { appeler } from "./api";
import { Icone } from "./icone";
import type { AccountView, ConnectState, Settings } from "./types";
import { AvisBox, messageErreur, Titre, usePolling, type Avis } from "./ui";

export function Comptes({ allerAuxReglages }: { allerAuxReglages: () => void }) {
  const [comptes, recharger] = usePolling(() => appeler<AccountView[]>("list_accounts"), 20_000);
  const [reglages] = usePolling(() => appeler<Settings>("get_settings"), 30_000);
  const [avis, setAvis] = useState<Avis>(null);
  const [attente, setAttente] = useState<string | null>(null);

  // Interroger la tentative de connexion jusqu'à la fin de l'aller-retour par le navigateur.
  useEffect(() => {
    if (!attente) return;
    const t = setInterval(() => {
      appeler<ConnectState | null>("connect_state", { attempt: attente }).then(
        (s) => {
          if (!s || s.state === "pending") return;
          setAttente(null);
          if (s.state === "done") setAvis({ type: "ok", texte: `Connecté : ${s.address}` });
          else setAvis({ type: "erreur", texte: s.message });
          recharger();
        },
        () => {},
      );
    }, 1000);
    return () => clearInterval(t);
  }, [attente, recharger]);

  const connecter = async () => {
    setAvis(null);
    try {
      setAttente(await appeler<string>("connect_m365"));
    } catch (e) {
      setAvis({ type: "erreur", texte: messageErreur(e) });
    }
  };

  const m365 = comptes?.filter((c) => c.account.kind === "m365") ?? [];

  return (
    <div className="flex flex-col">
      <Titre
        module="comptes"
        actions={
          <button type="button" className="btn-primaire" onClick={() => void connecter()} disabled={!!attente}>
            <Icone nom="login" className="text-[18px]" />
            {attente ? "En attente de la connexion…" : "Se connecter à Microsoft 365"}
          </button>
        }
      >
        Comptes
      </Titre>
      <div className="flex flex-col gap-3 pt-3">
        <AvisBox avis={avis} />
        {attente && (
          <p className="flex items-center gap-3 text-sm text-slate">
            <span className="chargeur" /> Terminez la connexion dans la page web qui vient de s'ouvrir (5 minutes maximum).
          </p>
        )}
        {reglages && !reglages.client_id && (
          <p className="rounded-md bg-brand-50 p-3 text-sm">
            L'identifiant d'application Entra n'est pas renseigné.{" "}
            <button type="button" className="font-medium text-brand underline" onClick={allerAuxReglages}>
              Ouvrir les réglages
            </button>
          </p>
        )}
        <h3 className="font-display text-sm font-semibold text-ink">Microsoft 365</h3>
        {m365.length === 0 ? (
          <p className="text-sm text-slate">Aucun compte connecté. Brevo et SMTP se configurent directement dans un profil.</p>
        ) : (
          m365.map((c) => <CarteCompte key={c.account.id} vue={c} apres={recharger} />)
        )}
      </div>
    </div>
  );
}

function CarteCompte({ vue, apres }: { vue: AccountView; apres: () => void }) {
  const d = vue.m365!;
  const [adresse, setAdresse] = useState("");
  const [avis, setAvis] = useState<Avis>(null);
  const [occupe, setOccupe] = useState(false);

  const run = async (f: () => Promise<unknown>, ok: string) => {
    setOccupe(true);
    try {
      await f();
      setAvis({ type: "ok", texte: ok });
      apres();
    } catch (e) {
      setAvis({ type: "erreur", texte: messageErreur(e) });
    } finally {
      setOccupe(false);
    }
  };

  return (
    <section className="flex flex-col gap-3 rounded-md border border-slate-200 p-4">
      <header className="flex items-start gap-3">
        <span className="flex h-11 w-11 shrink-0 items-center justify-center rounded-full bg-brand-50 font-display text-sm font-semibold text-brand">
          {d.display_name.split(/\s+/).filter(Boolean).slice(0, 2).map((m) => m[0]).join("").toUpperCase() || "M"}
        </span>
        <div className="min-w-0 flex-1">
          <p className="truncate text-sm font-medium text-ink">{d.display_name}</p>
          <p className="truncate text-xs text-slate">
            {d.address} · {d.tenant}
          </p>
          {d.aliases.length > 0 && <p className="truncate text-xs text-slate">Alias : {d.aliases.join(", ")}</p>}
        </div>
        <span className={`badge ${vue.connected ? "badge-ok" : "badge-erreur"}`}>{vue.connected ? "Connecté" : "Reconnexion nécessaire"}</span>
        <button
          type="button"
          className="btn-secondaire btn-petit btn-danger"
          disabled={occupe}
          onClick={() => {
            if (window.confirm("Déconnecter ce compte ? Les profils qui l'utilisent doivent d'abord être modifiés.")) void run(() => appeler("disconnect_account", { id: vue.account.id }), "Compte déconnecté.");
          }}
        >
          <Icone nom="logout" className="text-[16px]" />
          Déconnecter
        </button>
      </header>

      <div className="flex flex-col gap-2 border-t border-slate-100 pt-3">
        <h4 className="font-display text-sm font-semibold text-ink">Boîtes déléguées ou partagées</h4>
        {d.mailboxes.length === 0 && <p className="text-xs text-slate">Aucune. Ajoutez l'adresse d'une boîte à laquelle ce compte a accès.</p>}
        <ul className="flex flex-col gap-1">
          {d.mailboxes.map((m) => (
            <li key={m} className="flex items-center justify-between gap-2 rounded-md bg-slate-50 px-3 py-1.5 text-[13px]">
              <span className="truncate">{m}</span>
              <span className="flex shrink-0 gap-1">
                <button type="button" className="btn-secondaire btn-petit" disabled={occupe} onClick={() => void run(() => appeler("probe_mailbox", { accountId: vue.account.id, address: m }), `Accès vérifié : ${m}`)}>
                  <Icone nom="verified_user" className="text-[16px]" />
                  Vérifier
                </button>
                <button
                  type="button"
                  className="btn-secondaire btn-petit"
                  disabled={occupe}
                  onClick={() => {
                    const to = window.prompt(`Envoyer un message de test depuis ${m} à quelle adresse ?`, d.address);
                    if (to) void run(() => appeler("send_mailbox_test", { accountId: vue.account.id, mailbox: m, to }), "Message de test envoyé.");
                  }}
                >
                  <Icone nom="send" className="text-[16px]" />
                  Envoi test
                </button>
                <button type="button" className="bouton-rond" disabled={occupe} aria-label={`Retirer ${m}`} title="Retirer" onClick={() => void run(() => appeler("remove_mailbox", { accountId: vue.account.id, address: m }), "Boîte retirée.")}>
                  <Icone nom="delete" className="text-[18px]" />
                </button>
              </span>
            </li>
          ))}
        </ul>
        <form
          className="flex gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            if (adresse.trim()) void run(() => appeler("add_mailbox", { accountId: vue.account.id, address: adresse.trim() }).then(() => setAdresse("")), "Boîte ajoutée : l'accès en lecture est vérifié.");
          }}
        >
          <input className="champ-fin w-[320px]" type="email" placeholder="boite.partagee@votre-domaine.fr" value={adresse} onChange={(e) => setAdresse(e.target.value)} />
          <button type="submit" className="btn-secondaire" disabled={occupe || !adresse.trim()}>
            <Icone nom="add" className="text-[18px]" />
            Ajouter et vérifier
          </button>
        </form>
        <AvisBox avis={avis} />
      </div>
    </section>
  );
}

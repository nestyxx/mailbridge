import { LogIn, LogOut, Plus, ShieldCheck, Trash2 } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { appeler } from "./api";
import type { AccountView, ConnectState, Settings } from "./types";
import { AvisBox, messageErreur, Titre, usePolling, type Avis } from "./ui";

export function Comptes({ allerAuxReglages }: { allerAuxReglages: () => void }) {
  const [comptes, recharger] = usePolling(() => appeler<AccountView[]>("list_accounts"), 20_000);
  const [reglages] = usePolling(() => appeler<Settings>("get_settings"), 30_000);
  const [avis, setAvis] = useState<Avis>(null);
  const [attente, setAttente] = useState<string | null>(null);
  const tentative = useRef<string | null>(null);

  // Poll the sign-in attempt until the browser round trip finishes.
  useEffect(() => {
    if (!attente) return;
    const t = setInterval(() => {
      appeler<ConnectState | null>("connect_state", { attempt: attente }).then((s) => {
        if (!s || s.state === "pending") return;
        setAttente(null);
        if (s.state === "done") setAvis({ type: "ok", texte: `Connecté : ${s.address}` });
        else setAvis({ type: "erreur", texte: s.message });
        recharger();
      }, () => {});
    }, 1000);
    return () => clearInterval(t);
  }, [attente, recharger]);

  const connecter = async () => {
    setAvis(null);
    try {
      const id = await appeler<string>("connect_m365");
      tentative.current = id;
      setAttente(id);
    } catch (e) {
      setAvis({ type: "erreur", texte: messageErreur(e) });
    }
  };

  const m365 = comptes?.filter((c) => c.account.kind === "m365") ?? [];

  return (
    <div>
      <Titre
        actions={
          <button className="bouton bouton-actif" onClick={() => void connecter()} disabled={!!attente}>
            <LogIn size={14} />
            {attente ? "En attente de la connexion…" : "Se connecter à Microsoft 365"}
          </button>
        }
      >
        Comptes
      </Titre>
      <AvisBox avis={avis} />
      {attente && (
        <p className="my-3 flex items-center gap-3 text-[color:var(--color-doux)]">
          <span className="chargeur" /> Terminez la connexion dans la page web qui vient de s’ouvrir (2 minutes maximum).
        </p>
      )}
      {reglages && !reglages.client_id && (
        <p className="my-3 rounded-xl border border-[color:var(--color-ligne)] p-3 text-[13px]">
          L’identifiant d’application Entra n’est pas renseigné.{" "}
          <button className="underline" onClick={allerAuxReglages}>
            Ouvrir les réglages
          </button>
        </p>
      )}

      <h2 className="mb-2 mt-4 text-[15px] font-semibold">Microsoft 365</h2>
      {m365.length === 0 ? (
        <p className="text-[color:var(--color-doux)]">Aucun compte connecté. Brevo et SMTP se configurent directement dans un profil.</p>
      ) : (
        <div className="flex flex-col gap-3">
          {m365.map((c) => (
            <CarteCompte key={c.account.id} vue={c} apres={recharger} />
          ))}
        </div>
      )}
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
    <section className="carte-info p-4">
      <header className="flex items-start justify-between gap-3">
        <div>
          <p className="text-[16px] font-semibold">{d.display_name}</p>
          <p className="text-[13px] text-[color:var(--color-doux)]">
            {d.address} · {d.tenant}
          </p>
        </div>
        <div className="flex items-center gap-2">
          <span className={`badge ${vue.connected ? "badge-ok" : "badge-erreur"}`}>{vue.connected ? "Connecté" : "Reconnexion nécessaire"}</span>
          <button
            className="bouton bouton-danger"
            disabled={occupe}
            onClick={() => {
              if (window.confirm("Déconnecter ce compte ? Les profils qui l’utilisent doivent d’abord être modifiés.")) void run(() => appeler("disconnect_account", { id: vue.account.id }), "Compte déconnecté.");
            }}
          >
            <LogOut size={14} />
            Déconnecter
          </button>
        </div>
      </header>

      {d.aliases.length > 0 && <p className="mt-2 text-[13px] text-[color:var(--color-doux)]">Alias : {d.aliases.join(", ")}</p>}

      <h3 className="mb-2 mt-4 text-[13px] font-semibold">Boîtes déléguées ou partagées</h3>
      {d.mailboxes.length === 0 && <p className="text-[13px] text-[color:var(--color-doux)]">Aucune. Ajoutez l’adresse d’une boîte à laquelle ce compte a accès.</p>}
      <ul className="flex flex-col gap-1">
        {d.mailboxes.map((m) => (
          <li key={m} className="flex items-center justify-between gap-2 rounded-lg bg-[color:var(--color-fond)] px-3 py-1.5 text-[13px]">
            <span>{m}</span>
            <span className="flex gap-1">
              <button className="bouton" disabled={occupe} onClick={() => void run(() => appeler("probe_mailbox", { accountId: vue.account.id, address: m }), `Accès vérifié : ${m}`)}>
                <ShieldCheck size={14} />
                Vérifier
              </button>
              <button
                className="bouton"
                disabled={occupe}
                onClick={() => {
                  const to = window.prompt(`Envoyer un message de test depuis ${m} à quelle adresse ?`, d.address);
                  if (to) void run(() => appeler("send_mailbox_test", { accountId: vue.account.id, mailbox: m, to }), "Message de test envoyé.");
                }}
              >
                Envoi test
              </button>
              <button className="bouton bouton-danger" disabled={occupe} aria-label={`Retirer ${m}`} onClick={() => void run(() => appeler("remove_mailbox", { accountId: vue.account.id, address: m }), "Boîte retirée.")}>
                <Trash2 size={14} />
              </button>
            </span>
          </li>
        ))}
      </ul>
      <form
        className="mt-3 flex gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          if (adresse.trim()) void run(() => appeler("add_mailbox", { accountId: vue.account.id, address: adresse.trim() }).then(() => setAdresse("")), "Boîte ajoutée : l’accès en lecture est vérifié.");
        }}
      >
        <input className="champ w-[320px]" type="email" placeholder="boite.partagee@votre-domaine.fr" value={adresse} onChange={(e) => setAdresse(e.target.value)} />
        <button className="bouton" disabled={occupe || !adresse.trim()}>
          <Plus size={14} />
          Ajouter et vérifier
        </button>
      </form>
      <div className="mt-2">
        <AvisBox avis={avis} />
      </div>
    </section>
  );
}

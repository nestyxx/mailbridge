import { appeler } from "./api";
import { Icone } from "./icone";
import { Logo } from "./logo";
import type { AccountView, MessageRecord, Profile } from "./types";
import { usePolling } from "./ui";

type Cible = "profils" | "comptes" | "reglages";

/**
 * Assistant de premier lancement, affiché tant qu'aucun message n'a été reçu : il suit ce que l'utilisateur a réellement fait
 * (compte connecté, profil créé, logiciel connecté, premier message) et indique l'étape suivante.
 */
export function Demarrage({ allerA, profils, messages }: { allerA: (s: Cible) => void; profils: Profile[]; messages: MessageRecord[] }) {
  const [comptes] = usePolling(() => appeler<AccountView[]>("list_accounts"), 5_000);
  const [connexions] = usePolling(() => Promise.all(profils.map((p) => appeler<number | null>("last_login", { id: p.id }))), 5_000, [profils.length]);
  const aCompte = (comptes?.length ?? 0) > 0;
  const aProfil = profils.length > 0;
  const aLogiciel = (connexions ?? []).some((t) => !!t);
  const aMessage = messages.length > 0;

  const etapes: { fait: boolean; facultatif?: boolean; icone: string; titre: string; texte: string; cible: Cible; bouton: string; bloque?: boolean }[] = [
    { fait: aCompte, facultatif: true, icone: "account_circle", titre: "Connecter Microsoft 365", texte: "Facultatif : pour envoyer par Microsoft 365 ou copier chaque message dans les Éléments envoyés.", cible: "comptes", bouton: "Comptes" },
    { fait: aProfil, icone: "alternate_email", titre: "Créer un profil d'envoi", texte: "Un identifiant local, un moyen d'envoi (Brevo, Microsoft 365, SMTP) et, si vous le souhaitez, l'archivage. Des modèles sont proposés (Sage 50, scanner…).", cible: "profils", bouton: "Créer un profil" },
    { fait: aLogiciel, icone: "tune", titre: "Configurer votre logiciel", texte: "Dans Sage 50, votre ERP ou votre scanner : serveur 127.0.0.1, port, identifiant et mot de passe local, affichés dans le profil avec un bouton Copier.", cible: "profils", bouton: "Voir les valeurs", bloque: !aProfil },
    { fait: aMessage, icone: "mark_email_read", titre: "Envoyer un premier e-mail", texte: "Depuis votre logiciel, ou avec « Envoyer un message de test » dans le profil. Il apparaîtra ici.", cible: "profils", bouton: "Message de test", bloque: !aProfil },
  ];
  const courante = etapes.findIndex((e) => !e.fait && !e.facultatif);
  const faites = etapes.filter((e) => e.fait && !e.facultatif).length;

  return (
    <section className="mt-3 flex flex-col gap-4 rounded-md border border-slate-200 p-5">
      <header className="flex items-center gap-4">
        <span className="flex h-14 w-14 shrink-0 items-center justify-center rounded-xl bg-brand-50">
          <Logo taille={34} />
        </span>
        <div className="flex-1">
          <h3 className="font-display text-base font-semibold text-ink">Bienvenue dans MailBridge</h3>
          <p className="text-sm text-slate">{aProfil ? "Plus que quelques minutes avant le premier envoi." : "Quelques étapes pour que votre logiciel envoie ses e-mails par un canal moderne et authentifié."}</p>
        </div>
        <span className="badge badge-attente shrink-0">{faites} / 3 étapes</span>
      </header>
      <ol className="flex flex-col gap-1">
        {etapes.map((e, i) => (
          <li key={e.titre} className={`flex items-center gap-3 rounded-md px-2 py-2 ${i === courante ? "bg-brand-50" : ""}`}>
            <span className={`flex h-7 w-7 shrink-0 items-center justify-center rounded-full font-display text-xs font-semibold ${e.fait ? "bg-mint-50 text-mint-700" : i === courante ? "bg-brand text-white" : "bg-slate-100 text-slate"}`}>
              {e.fait ? <Icone nom="check" className="text-[16px]" /> : i + 1}
            </span>
            <span className="min-w-0 flex-1">
              <span className="block text-sm font-medium text-ink">
                {e.titre}
                {e.facultatif && <span className="ml-2 text-xs font-normal text-slate">facultatif</span>}
              </span>
              <span className="block text-xs text-slate">{e.texte}</span>
            </span>
            {!e.fait && (
              <button type="button" className={`${i === courante ? "btn-primaire" : "btn-secondaire"} btn-petit shrink-0`} disabled={e.bloque} onClick={() => allerA(e.cible)} title={e.bloque ? "Créez d'abord un profil" : undefined}>
                <Icone nom={e.icone} className="text-[16px]" />
                {e.bouton}
              </button>
            )}
          </li>
        ))}
      </ol>
    </section>
  );
}

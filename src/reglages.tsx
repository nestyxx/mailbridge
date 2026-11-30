import { useEffect, useState } from "react";
import { appeler, dansTauri } from "./api";
import { Icone } from "./icone";
import type { EtatMaj } from "./maj";
import type { PreferenceTheme } from "./theme";
import type { CaStatus, ImportReport, ListenerStatus, NetworkInfo, Settings } from "./types";
import { AvisBox, Champ, Groupe, messageErreur, ouvrirLien, Titre, usePolling, type Avis } from "./ui";

export function Reglages({ theme, setTheme, maj }: { theme: PreferenceTheme; setTheme: (t: PreferenceTheme) => void; maj: EtatMaj }) {
  const [charge] = usePolling(() => appeler<Settings>("get_settings"), 60_000);
  const [s, setS] = useState<Settings | null>(null);
  const [ecoutes, setEcoutes] = useState<ListenerStatus[]>([]);
  const [avis, setAvis] = useState<Avis>(null);
  const [auto, setAuto] = useState<boolean | null>(null);
  const [version, setVersion] = useState("");
  const [ca, rechargerCa] = usePolling(() => appeler<CaStatus>("ca_status"), 15_000);
  const [diagOn, setDiagOn] = useState(false);
  const [reseau, setReseau] = useState<NetworkInfo | null>(null);
  const [lignes, rechargerLignes] = usePolling(() => appeler<string[]>("diag_lines"), 2_000);

  useEffect(() => {
    if (charge && !s) setS(charge);
  }, [charge, s]);
  useEffect(() => {
    appeler<ListenerStatus[]>("listeners").then(setEcoutes, () => {});
    appeler<boolean>("diag_enabled").then(setDiagOn, () => {});
    appeler<NetworkInfo>("network_info").then(setReseau, () => {});
    if (dansTauri()) {
      void import("@tauri-apps/plugin-autostart").then((m) => m.isEnabled().then(setAuto, () => {}));
      void import("@tauri-apps/api/app").then((m) => m.getVersion().then(setVersion, () => {}));
    }
  }, []);

  const enregistrer = async () => {
    if (!s) return;
    try {
      setEcoutes(await appeler<ListenerStatus[]>("save_settings", { settings: s }));
      setAvis({ type: "ok", texte: "Réglages enregistrés." });
    } catch (e) {
      setAvis({ type: "erreur", texte: messageErreur(e) });
    }
  };

  const basculerAuto = async (on: boolean) => {
    const m = await import("@tauri-apps/plugin-autostart");
    await (on ? m.enable() : m.disable());
    setAuto(on);
  };

  const installer = async (machine: boolean) => {
    try {
      await appeler("install_ca", { machine });
      setAvis({ type: "ok", texte: "Certificat installé." });
      rechargerCa();
    } catch (e) {
      setAvis({ type: "erreur", texte: messageErreur(e) });
    }
  };

  const exporterCa = () =>
    appeler<string>("export_ca").then(
      (p) => setAvis({ type: "ok", texte: `Certificat exporté : ${p}. À installer (autorités de certification racines de confiance) sur chaque poste qui doit vérifier le serveur.` }),
      (e) => setAvis({ type: "erreur", texte: messageErreur(e) }),
    );

  const exporter = () =>
    appeler<string>("export_config").then(
      (p) => setAvis({ type: "ok", texte: `Configuration exportée (sans aucun mot de passe ni clé) : ${p}` }),
      (e) => setAvis({ type: "erreur", texte: messageErreur(e) }),
    );

  const importer = async () => {
    try {
      const { open } = await import("@tauri-apps/plugin-dialog");
      const chemin = await open({ multiple: false, filters: [{ name: "Configuration MailBridge", extensions: ["json"] }] });
      if (!chemin || Array.isArray(chemin)) return;
      const r = await appeler<ImportReport>("import_config", { path: chemin });
      setS(await appeler<Settings>("get_settings"));
      setEcoutes(await appeler<ListenerStatus[]>("listeners"));
      const morceaux = [`${r.added.length} profil(s) importé(s)`];
      if (r.skipped.length) morceaux.push(`${r.skipped.length} ignoré(s) (identifiant déjà utilisé)`);
      if (r.to_complete.length) morceaux.push(`à compléter et activer : ${r.to_complete.join(", ")} (mots de passe, clés ou comptes à ressaisir)`);
      setAvis({ type: "ok", texte: morceaux.join(" · ") + "." });
    } catch (e) {
      setAvis({ type: "erreur", texte: messageErreur(e) });
    }
  };

  if (!s) return <Titre module="reglages">Réglages</Titre>;
  const maj_ = (p: Partial<Settings>) => setS({ ...s, ...p });
  const ecoute = (k: "listen_587" | "listen_465" | "listen_25", kp: "port_submission" | "port_smtps" | "port_smtp", libelle: string) => (
    <div className="flex items-center gap-3">
      <label className="flex flex-1 items-center gap-2 text-[13px]">
        <input type="checkbox" checked={s[k]} onChange={(e) => maj_({ [k]: e.target.checked })} />
        {libelle}
      </label>
      <label className="flex items-center gap-2 text-xs text-slate">
        Port
        <input className="champ-fin w-[84px] font-mono" type="number" min={1} max={65535} value={s[kp]} disabled={!s[k]} onChange={(e) => maj_({ [kp]: Number(e.target.value) })} />
      </label>
    </div>
  );

  return (
    <div className="flex max-w-2xl flex-col">
      <Titre
        module="reglages"
        actions={
          <button type="button" className="btn-primaire" onClick={() => void enregistrer()}>
            <Icone nom="save" className="text-[18px]" />
            Enregistrer
          </button>
        }
      >
        Réglages
      </Titre>
      <div className="flex flex-col gap-5 pt-3">
        <AvisBox avis={avis} />

        <Groupe titre="Serveur SMTP local" icone="dns">
          <p className="text-xs text-slate">
            Écoute sur 127.0.0.1 (ce poste), authentification obligatoire. Les ports usuels sont 587 (STARTTLS) et 465 (TLS direct) ; certains logiciels, comme Sage 50, ne proposent que ceux-là. Vous pouvez choisir d'autres numéros.
          </p>
          <div className="flex flex-col gap-2">
            {ecoute("listen_587", "port_submission", "STARTTLS (soumission)")}
            {ecoute("listen_465", "port_smtps", "TLS direct (SMTPS)")}
            {ecoute("listen_25", "port_smtp", "STARTTLS, pour les logiciels qui ne connaissent que le port 25")}
          </div>
          <label className="flex items-start gap-2 text-[13px]">
            <input type="checkbox" className="mt-0.5" checked={s.listen_network} onChange={(e) => maj_({ listen_network: e.target.checked })} />
            <span>
              Écouter aussi sur le réseau local
              <span className="block text-xs text-slate">Pour que d'autres postes (logiciel, scanner, serveur) envoient par ce serveur. Seules les adresses privées du réseau local sont acceptées, jamais Internet, et l'authentification reste obligatoire. Windows peut demander d'autoriser MailBridge dans le pare-feu.</span>
            </span>
          </label>
          {s.listen_network && reseau && (
            <div className="flex flex-col gap-2 rounded-md bg-slate-50 p-3 text-[13px]">
              <p>
                Dans les autres postes, saisissez comme serveur SMTP : <b className="font-mono font-medium">{reseau.hostname ?? "—"}</b>
                {reseau.addresses.length > 0 && (
                  <>
                    {" "}
                    ou <b className="font-mono font-medium">{reseau.addresses.join(", ")}</b>
                  </>
                )}
                .
              </p>
              <p className="text-xs text-slate">Le certificat du serveur porte ce nom et cette adresse. Si un poste vérifie le certificat, installez-y l'autorité ci-dessous.</p>
              <button type="button" className="btn-secondaire btn-petit self-start" onClick={() => void exporterCa()}>
                <Icone nom="download" className="text-[16px]" />
                Exporter le certificat du réseau
              </button>
            </div>
          )}
          <ul className="flex flex-col gap-1 text-[13px]">
            {ecoutes.map((e) => (
              <li key={e.label} className="flex items-center gap-2">
                <span className={`badge ${e.address ? "badge-ok" : "badge-erreur"}`}>{e.address ? "À l'écoute" : "Indisponible"}</span>
                {e.label} {e.address && <span className="font-mono text-xs text-slate">{e.address}</span>}
                {e.error && <span className="text-red-700">{e.error} (port déjà utilisé ?)</span>}
              </li>
            ))}
          </ul>
        </Groupe>

        <Groupe titre="Certificat local" icone="verified_user">
          <p className="text-xs text-slate">Si le logiciel exige un chiffrement et vérifie le certificat, installez l'autorité locale de MailBridge dans Windows. Elle n'est valable que pour localhost et 127.0.0.1.</p>
          {ca && (
            <>
              <p className="flex flex-wrap gap-2">
                <span className={`badge ${ca.installed_user ? "badge-ok" : ""}`}>Utilisateur courant : {ca.installed_user ? "installé" : "non installé"}</span>
                <span className={`badge ${ca.installed_machine ? "badge-ok" : ""}`}>Ordinateur : {ca.installed_machine ? "installé" : "non installé"}</span>
              </p>
              <div className="flex flex-wrap gap-2">
                <button type="button" className="btn-secondaire" onClick={() => void installer(false)}>
                  Installer pour l'utilisateur courant
                </button>
                <button type="button" className="btn-secondaire" onClick={() => void installer(true)} title="Demande une élévation (UAC). À utiliser si le logiciel tourne sous un autre compte ou en service.">
                  Installer pour tout l'ordinateur
                </button>
              </div>
              <p className="break-all font-mono text-xs text-slate">{ca.path}</p>
            </>
          )}
        </Groupe>

        <Groupe titre="Microsoft 365" icone="cloud">
          <div className="grid grid-cols-2 gap-3">
            <Champ label="Identifiant d'application (client ID)" aide="Inscription d'application Entra de type client public : voir docs/entra-app-registration.md.">
              <input className="champ-fin w-full" value={s.client_id} onChange={(e) => maj_({ client_id: e.target.value })} placeholder="00000000-0000-0000-0000-000000000000" />
            </Champ>
            <Champ label="Locataire (tenant)" aide="« organizations » convient à la plupart des cas, sinon l'ID ou le domaine du tenant.">
              <input className="champ-fin w-full" value={s.tenant} onChange={(e) => maj_({ tenant: e.target.value })} />
            </Champ>
          </div>
        </Groupe>

        <Groupe titre="Notifications" icone="notifications">
          <label className="flex items-center gap-2 text-[13px]">
            <input type="checkbox" checked={s.notify_failures} onChange={(e) => maj_({ notify_failures: e.target.checked })} />
            Me prévenir par une notification Windows quand un envoi ou une copie échoue
          </label>
          <p className="text-xs text-slate">Une seule notification par échec. L'icône de la zone de notification reçoit aussi une pastille rouge avec le nombre d'échecs tant qu'ils ne sont pas traités.</p>
          <label className="flex items-center gap-2 text-[13px]">
            <input type="checkbox" checked={s.daily_summary} onChange={(e) => maj_({ daily_summary: e.target.checked })} />
            Un résumé des dernières 24 h chaque matin, à partir de
            <select className="champ-fin" value={s.summary_hour} disabled={!s.daily_summary} onChange={(e) => maj_({ summary_hour: Number(e.target.value) })} aria-label="Heure du résumé">
              {Array.from({ length: 24 }, (_, h) => (
                <option key={h} value={h}>
                  {String(h).padStart(2, "0")} h
                </option>
              ))}
            </select>
          </label>
          <p className="text-xs text-slate">Envoyés, échecs, copies non archivées et rebonds. Rien n'est affiché les jours sans message. Quand un profil approche de sa limite d'envois par 24 h (80 %) puis l'atteint, une notification le dit aussi.</p>
        </Groupe>

        <Groupe titre="Apparence" icone="palette">
          <p className="text-xs text-slate">Comme les autres applications Arobase : clair, sombre, ou automatique (suit Windows). Le menu de gauche peut aussi être réduit aux icônes, et l'historique passe en affichage compact avec le bouton de son en-tête.</p>
          <div className="groupe-onglets self-start" role="group" aria-label="Thème">
            {(
              [
                ["auto", "Automatique", "brightness_auto"],
                ["clair", "Clair", "light_mode"],
                ["sombre", "Sombre", "dark_mode"],
              ] as const
            ).map(([id, libelle, icone]) => (
              <button key={id} type="button" className={`tab-item inline-flex items-center gap-1.5${theme === id ? " actif" : ""}`} aria-pressed={theme === id} onClick={() => setTheme(id)}>
                <Icone nom={icone} className="text-[16px]" />
                {libelle}
              </button>
            ))}
          </div>
        </Groupe>

        <Groupe titre="Application" icone="settings">
          {auto !== null && (
            <label className="flex items-center gap-2 text-[13px]">
              <input type="checkbox" checked={auto} onChange={(e) => void basculerAuto(e.target.checked)} />
              Démarrer avec Windows (réduit dans la zone de notification)
            </label>
          )}
          <Champ label="Conservation du contenu des messages (jours)" aide="Passé ce délai, le contenu est supprimé ; l'historique garde les métadonnées. 0 = conserver.">
            <input className="champ-fin w-[120px]" type="number" min={0} value={s.purge_days} onChange={(e) => maj_({ purge_days: Number(e.target.value) })} />
          </Champ>
        </Groupe>

        <Groupe titre="Sauvegarde de la configuration" icone="backup">
          <p className="text-xs text-slate">
            Exporte les profils et les réglages dans un fichier JSON, pour les retrouver sur un autre poste ou après une réinstallation. <b className="font-medium">Aucun mot de passe, clé ni jeton n'est exporté</b> : à l'import, les profils concernés sont créés désactivés, avec un nouveau mot de passe local, et il faut ressaisir leurs clés.
          </p>
          <div className="flex gap-2">
            <button type="button" className="btn-secondaire" onClick={() => void exporter()}>
              <Icone nom="download" className="text-[18px]" />
              Exporter la configuration
            </button>
            <button type="button" className="btn-secondaire" onClick={() => void importer()}>
              <Icone nom="upload_file" className="text-[18px]" />
              Importer…
            </button>
          </div>
        </Groupe>

        <Groupe titre="Mises à jour" icone="system_update">
          <div className="flex items-center gap-2 text-sm">
            <span className="flex-1 text-slate">
              Version {version || "…"}
              {maj.message ? ` · ${maj.message}` : ""}
            </span>
            {maj.maj ? (
              <button type="button" className="btn-primaire btn-petit" disabled={maj.enCours} onClick={() => void maj.installer()}>
                Mettre à jour
              </button>
            ) : (
              <button type="button" className="btn-secondaire btn-petit" onClick={() => void maj.verifier(true)}>
                Rechercher une mise à jour
              </button>
            )}
          </div>
          <p className="text-xs text-slate">Les mises à jour sont vérifiées au démarrage puis toutes les 4 heures. Le paquet est signé : l'application refuse tout fichier non signé par Arobase.</p>
        </Groupe>

        <Groupe titre="Diagnostic SMTP" icone="bug_report">
          <p className="text-xs text-slate">Journalise le dialogue avec le logiciel (EHLO, STARTTLS, AUTH, MAIL FROM, taille) pour voir ce qu'il tolère. Jamais de contenu de message, de mot de passe ni d'adresse complète.</p>
          <div className="flex items-center gap-3">
            <label className="flex items-center gap-2 text-[13px]">
              <input
                type="checkbox"
                checked={diagOn}
                onChange={(e) => {
                  setDiagOn(e.target.checked);
                  void appeler("set_diag", { on: e.target.checked });
                }}
              />
              Activer le diagnostic
            </label>
            <button type="button" className="btn-secondaire btn-petit" onClick={() => void appeler("clear_diag").then(rechargerLignes)}>
              Vider
            </button>
          </div>
          <pre className="max-h-[220px] overflow-auto rounded-md bg-slate-50 p-3 font-mono text-xs leading-relaxed">{lignes && lignes.length ? lignes.join("\n") : "Aucun événement."}</pre>
        </Groupe>

        <Groupe titre="Raccourcis de l'historique" icone="keyboard">
          <ul className="grid grid-cols-[auto_1fr] items-center gap-x-3 gap-y-1.5 text-[13px]">
            {(
              [
                ["/", "Aller à la recherche"],
                ["↑ ↓  ou  k j", "Message précédent / suivant (ouvre le détail)"],
                ["Échap", "Fermer le détail"],
              ] as const
            ).map(([touche, texte]) => (
              <li key={touche} className="contents">
                <kbd className="justify-self-start rounded border border-slate-200 bg-slate-50 px-1.5 py-0.5 font-mono text-xs">{touche}</kbd>
                <span className="text-slate">{texte}</span>
              </li>
            ))}
          </ul>
        </Groupe>

        <Groupe titre="Soutenir le projet" icone="favorite">
          <p className="text-[13px] text-slate">
            MailBridge est libre, gratuit et sans publicité, développé sur le temps libre. S'il vous rend service, vous pouvez m'offrir un café : c'est facultatif, sans contrepartie, et cela m'aide à consacrer du temps aux corrections et aux nouveautés. Un ticket, une idée ou une étoile sur le dépôt aident tout autant.
          </p>
          <div className="flex flex-wrap gap-2">
            <button type="button" className="btn-primaire" onClick={() => ouvrirLien("https://ko-fi.com/nestyx")}>
              <Icone nom="coffee" className="text-[18px]" />
              Offrir un café
            </button>
            <button type="button" className="btn-secondaire" onClick={() => ouvrirLien("https://github.com/nestyxx/mailbridge")}>
              <Icone nom="open_in_new" className="text-[18px]" />
              Dépôt GitHub
            </button>
            <button type="button" className="btn-secondaire" onClick={() => ouvrirLien("https://github.com/nestyxx/mailbridge/issues/new/choose")}>
              <Icone nom="bug_report" className="text-[18px]" />
              Signaler un problème
            </button>
          </div>
        </Groupe>
      </div>
    </div>
  );
}

import { useEffect, useState } from "react";
import { appeler, dansTauri } from "./api";
import { Icone } from "./icone";
import type { PreferenceTheme } from "./theme";
import type { CaStatus, ListenerStatus, Settings } from "./types";
import { AvisBox, Champ, Groupe, messageErreur, Titre, usePolling, type Avis } from "./ui";

export function Reglages({ theme, setTheme }: { theme: PreferenceTheme; setTheme: (t: PreferenceTheme) => void }) {
  const [charge] = usePolling(() => appeler<Settings>("get_settings"), 60_000);
  const [s, setS] = useState<Settings | null>(null);
  const [ecoutes, setEcoutes] = useState<ListenerStatus[]>([]);
  const [avis, setAvis] = useState<Avis>(null);
  const [auto, setAuto] = useState<boolean | null>(null);
  const [ca, rechargerCa] = usePolling(() => appeler<CaStatus>("ca_status"), 15_000);
  const [diagOn, setDiagOn] = useState(false);
  const [lignes, rechargerLignes] = usePolling(() => appeler<string[]>("diag_lines"), 2_000);

  useEffect(() => {
    if (charge && !s) setS(charge);
  }, [charge, s]);
  useEffect(() => {
    appeler<ListenerStatus[]>("listeners").then(setEcoutes, () => {});
    appeler<boolean>("diag_enabled").then(setDiagOn, () => {});
    if (dansTauri()) void import("@tauri-apps/plugin-autostart").then((m) => m.isEnabled().then(setAuto, () => {}));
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

  if (!s) return <Titre module="reglages">Réglages</Titre>;
  const maj = (p: Partial<Settings>) => setS({ ...s, ...p });
  const case_ = (k: "listen_587" | "listen_465" | "listen_25", label: string) => (
    <label className="flex items-center gap-2 text-[13px]">
      <input type="checkbox" checked={s[k]} onChange={(e) => maj({ [k]: e.target.checked })} />
      {label}
    </label>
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
          <p className="text-xs text-slate">Écoute uniquement sur 127.0.0.1. La liste de ports de Sage propose 465 et 587.</p>
          <div className="flex flex-col gap-1.5">
            {case_("listen_587", "Port 587 (STARTTLS)")}
            {case_("listen_465", "Port 465 (TLS implicite)")}
            {case_("listen_25", "Port 25 (STARTTLS), pour les logiciels qui ne connaissent que celui-là")}
          </div>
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
          <p className="text-xs text-slate">Si Sage exige un chiffrement et vérifie le certificat, installez l'autorité locale de MailBridge dans Windows. Elle n'est valable que pour localhost et 127.0.0.1.</p>
          {ca && (
            <>
              <p className="flex flex-wrap gap-2">
                <span className={`badge ${ca.installed_user ? "badge-ok" : ""}`}>Utilisateur courant : {ca.installed_user ? "installé" : "non installé"}</span>
                <span className={`badge ${ca.installed_machine ? "badge-ok" : ""}`}>Ordinateur : {ca.installed_machine ? "installé" : "non installé"}</span>
              </p>
              <div className="flex gap-2">
                <button type="button" className="btn-secondaire" onClick={() => void installer(false)}>
                  Installer pour l'utilisateur courant
                </button>
                <button type="button" className="btn-secondaire" onClick={() => void installer(true)} title="Demande une élévation (UAC). À utiliser si Sage tourne sous un autre compte ou en service.">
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
              <input className="champ-fin w-full" value={s.client_id} onChange={(e) => maj({ client_id: e.target.value })} placeholder="00000000-0000-0000-0000-000000000000" />
            </Champ>
            <Champ label="Locataire (tenant)" aide="« organizations » convient à la plupart des cas, sinon l'ID ou le domaine du tenant.">
              <input className="champ-fin w-full" value={s.tenant} onChange={(e) => maj({ tenant: e.target.value })} />
            </Champ>
          </div>
        </Groupe>

        <Groupe titre="Apparence" icone="palette">
          <p className="text-xs text-slate">Comme les autres applications Arobase : clair, sombre, ou automatique (suit Windows). Le menu de gauche peut aussi être réduit aux icônes.</p>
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
            <input className="champ-fin w-[120px]" type="number" min={0} value={s.purge_days} onChange={(e) => maj({ purge_days: Number(e.target.value) })} />
          </Champ>
        </Groupe>

        <Groupe titre="Diagnostic SMTP" icone="bug_report">
          <p className="text-xs text-slate">Journalise le dialogue avec Sage (EHLO, STARTTLS, AUTH, MAIL FROM, taille) pour voir ce qu'il tolère. Jamais de contenu de message, de mot de passe ni d'adresse complète.</p>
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
      </div>
    </div>
  );
}

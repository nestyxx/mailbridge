import { ShieldCheck } from "lucide-react";
import { useEffect, useState } from "react";
import { appeler, dansTauri } from "./api";
import type { CaStatus, ListenerStatus, Settings } from "./types";
import type { PreferenceTheme } from "./theme";
import { AvisBox, Champ, messageErreur, Titre, usePolling, type Avis } from "./ui";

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

  if (!s) return <Titre>Réglages</Titre>;
  const maj = (p: Partial<Settings>) => setS({ ...s, ...p });
  const case_ = (k: "listen_587" | "listen_465" | "listen_25", label: string) => (
    <label className="flex items-center gap-2 text-[13px]">
      <input type="checkbox" checked={s[k]} onChange={(e) => maj({ [k]: e.target.checked })} />
      {label}
    </label>
  );

  return (
    <div className="flex flex-col gap-4">
      <Titre
        actions={
          <button className="bouton bouton-actif" onClick={() => void enregistrer()}>
            Enregistrer
          </button>
        }
      >
        Réglages
      </Titre>
      <AvisBox avis={avis} />

      <section className="carte-info p-4">
        <h2 className="mb-2 text-[15px] font-semibold">Serveur SMTP local</h2>
        <p className="mb-2 text-[13px] text-[color:var(--color-doux)]">Écoute uniquement sur 127.0.0.1. La liste de ports de Sage propose 465 et 587.</p>
        <div className="flex flex-col gap-1">
          {case_("listen_587", "Port 587 (STARTTLS)")}
          {case_("listen_465", "Port 465 (TLS implicite)")}
          {case_("listen_25", "Port 25 (STARTTLS), pour les logiciels qui ne connaissent que celui-là")}
        </div>
        <ul className="mt-3 flex flex-col gap-1 text-[13px]">
          {ecoutes.map((e) => (
            <li key={e.label} className="flex items-center gap-2">
              <span className={`badge ${e.address ? "badge-ok" : "badge-erreur"}`}>{e.address ? "À l’écoute" : "Indisponible"}</span>
              {e.label} {e.address && <span className="text-[color:var(--color-doux)]">{e.address}</span>}
              {e.error && <span className="text-[color:var(--color-erreur)]">{e.error} (port déjà utilisé ?)</span>}
            </li>
          ))}
        </ul>
      </section>

      <section className="carte-info p-4">
        <h2 className="mb-2 flex items-center gap-2 text-[15px] font-semibold">
          <ShieldCheck size={16} /> Certificat local
        </h2>
        <p className="mb-2 text-[13px] text-[color:var(--color-doux)]">
          Si Sage exige un chiffrement et vérifie le certificat, installez l’autorité locale de MailBridge dans Windows. Elle n’est valable que pour localhost et 127.0.0.1.
        </p>
        {ca && (
          <>
            <p className="mb-2 flex flex-wrap gap-2 text-[13px]">
              <span className={`badge ${ca.installed_user ? "badge-ok" : ""}`}>Utilisateur courant : {ca.installed_user ? "installé" : "non installé"}</span>
              <span className={`badge ${ca.installed_machine ? "badge-ok" : ""}`}>Ordinateur : {ca.installed_machine ? "installé" : "non installé"}</span>
            </p>
            <div className="flex gap-2">
              <button className="bouton" onClick={() => void installer(false)}>
                Installer pour l’utilisateur courant
              </button>
              <button className="bouton" onClick={() => void installer(true)} title="Demande une élévation (UAC). À utiliser si Sage tourne sous un autre compte ou en service.">
                Installer pour tout l’ordinateur
              </button>
            </div>
            <p className="mt-2 break-all text-[12px] text-[color:var(--color-doux)]">Fichier : {ca.path}</p>
          </>
        )}
      </section>

      <section className="carte-info p-4">
        <h2 className="mb-2 text-[15px] font-semibold">Microsoft 365</h2>
        <div className="grid grid-cols-2 gap-3">
          <Champ label="Identifiant d’application (client ID)" aide="Enregistrement d’application Entra de type client public : voir docs/entra-app-registration.md.">
            <input className="champ" value={s.client_id} onChange={(e) => maj({ client_id: e.target.value })} placeholder="00000000-0000-0000-0000-000000000000" />
          </Champ>
          <Champ label="Locataire (tenant)" aide="« organizations » convient à la plupart des cas, sinon l’ID ou le domaine du tenant.">
            <input className="champ" value={s.tenant} onChange={(e) => maj({ tenant: e.target.value })} />
          </Champ>
        </div>
      </section>

      <section className="carte-info p-4">
        <h2 className="mb-2 text-[15px] font-semibold">Application</h2>
        <div className="flex flex-col gap-3">
          {auto !== null && (
            <label className="flex items-center gap-2 text-[13px]">
              <input type="checkbox" checked={auto} onChange={(e) => void basculerAuto(e.target.checked)} />
              Démarrer avec Windows (réduit dans la zone de notification)
            </label>
          )}
          <Champ label="Thème">
            <div className="segments self-start">
              {(["auto", "clair", "sombre"] as const).map((t) => (
                <button key={t} className="segment" aria-pressed={theme === t} onClick={() => setTheme(t)}>
                  {t === "auto" ? "Auto" : t === "clair" ? "Clair" : "Sombre"}
                </button>
              ))}
            </div>
          </Champ>
          <Champ label="Conservation du contenu des messages (jours)" aide="Passé ce délai, le contenu est supprimé ; l’historique garde les métadonnées. 0 = conserver.">
            <input className="champ w-[120px]" type="number" min={0} value={s.purge_days} onChange={(e) => maj({ purge_days: Number(e.target.value) })} />
          </Champ>
        </div>
      </section>

      <section className="carte-info p-4">
        <h2 className="mb-2 text-[15px] font-semibold">Diagnostic SMTP</h2>
        <p className="mb-2 text-[13px] text-[color:var(--color-doux)]">
          Journalise le dialogue avec Sage (EHLO, STARTTLS, AUTH, MAIL FROM, taille) pour voir ce qu’il tolère. Jamais de contenu de message, de mot de passe ni d’adresse complète.
        </p>
        <div className="mb-2 flex items-center gap-3">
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
          <button className="bouton" onClick={() => void appeler("clear_diag").then(rechargerLignes)}>
            Vider
          </button>
        </div>
        <pre className="max-h-[220px] overflow-auto rounded-xl bg-[color:var(--color-fond)] p-3 text-[12px] leading-relaxed">{lignes && lignes.length ? lignes.join("\n") : "Aucun événement."}</pre>
      </section>
    </div>
  );
}

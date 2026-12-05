import { useState, type CSSProperties } from "react";
import { appeler } from "./api";
import { BarreTitre } from "./barre-titre";
import { Comptes } from "./comptes";
import { Historique } from "./historique";
import { Icone } from "./icone";
import { Infobulles } from "./infobulle";
import { Logo } from "./logo";
import { Profils } from "./profils";
import { useMiseAJour } from "./maj";
import { Reglages } from "./reglages";
import { useTheme, type PreferenceTheme } from "./theme";
import type { ListenerStatus, MessageRecord } from "./types";
import { ACCENTS, usePolling } from "./ui";

type Section = "historique" | "profils" | "comptes" | "reglages";

const ENTREES: { id: Section; libelle: string; icone: string }[] = [
  { id: "historique", libelle: "Historique", icone: "history" },
  { id: "profils", libelle: "Profils d'envoi", icone: "alternate_email" },
  { id: "comptes", libelle: "Comptes", icone: "account_circle" },
];

const CLE_MENU = "mailbridge.menu-reduit";
const THEMES: { id: PreferenceTheme; libelle: string; icone: string }[] = [
  { id: "auto", libelle: "Thème : auto", icone: "brightness_auto" },
  { id: "clair", libelle: "Thème : clair", icone: "light_mode" },
  { id: "sombre", libelle: "Thème : sombre", icone: "dark_mode" },
];

/** Navigation de gauche, construite comme celle du Softphone et du Webgest : fond gris clair, entrées de 36 px, icône colorée au survol et sur l'entrée active,
 *  pastilles teintées, état en bas. Peut être réduite aux icônes (mémorisé). */
function Navigation({ section, onChoisir, theme, setTheme }: { section: Section; onChoisir: (s: Section) => void; theme: PreferenceTheme; setTheme: (t: PreferenceTheme) => void }) {
  const [reduit, setReduit] = useState(() => {
    try {
      return localStorage.getItem(CLE_MENU) === "1";
    } catch {
      return false;
    }
  });
  const basculer = () => {
    setReduit(!reduit);
    try {
      localStorage.setItem(CLE_MENU, reduit ? "0" : "1");
    } catch {
      /* stockage indisponible */
    }
  };
  const [messages] = usePolling(() => appeler<MessageRecord[]>("list_messages", { profileId: null, text: null, limit: 200 }), 5_000);
  const [ecoutes] = usePolling(() => appeler<ListenerStatus[]>("listeners"), 10_000);
  const [enPause] = usePolling(() => appeler<boolean>("paused"), 3_000);
  const problemes = messages?.filter((m) => m.transport_status === "failed" || (m.transport_status === "sent" && m.copy_status === "failed")).length ?? 0;
  const actifs = ecoutes?.filter((e) => e.address) ?? [];
  const enLigne = actifs.length > 0;
  const prochain = THEMES[(THEMES.findIndex((t) => t.id === theme) + 1) % THEMES.length];
  const courant = THEMES.find((t) => t.id === theme)!;

  const lien = (id: string, libelle: string, icone: string, actif: boolean, onClick: () => void, pastille?: number, titre?: string) => (
    <button
      key={id}
      type="button"
      onClick={onClick}
      title={titre ?? (reduit ? libelle : undefined)}
      aria-label={libelle}
      aria-current={actif ? "page" : undefined}
      className={`lien-nav${actif ? " actif" : ""}${reduit ? " reduit" : ""}`}
      style={{ "--accent": ACCENTS[id] ?? "#64748B" } as CSSProperties}
    >
      <Icone nom={icone} className="text-[20px]" />
      {!reduit && <span className="truncate">{libelle}</span>}
      {pastille ? <span className="pastille-nav" style={id === "historique" ? ({ "--accent": "#E11D48" } as CSSProperties) : undefined}>{pastille}</span> : null}
    </button>
  );
  const entree = (id: Section, libelle: string, icone: string, pastille?: number) => lien(id, libelle, icone, section === id, () => onChoisir(id), pastille);

  return (
    <aside className={`flex shrink-0 flex-col overflow-y-auto overflow-x-hidden border-r border-slate-100 bg-slate-50 px-3 py-4 ${reduit ? "nav-reduit" : "w-52"}`}>
      <div className={`mb-4 flex h-9 items-center gap-2 ${reduit ? "justify-center" : "px-2"}`}>
        <Logo taille={24} />
        {!reduit && <span className="font-display text-[15px] font-semibold leading-none text-ink">MailBridge</span>}
      </div>

      <nav className="flex flex-1 flex-col gap-0.5">
        {entree("historique", "Historique", "history", problemes || undefined)}
        {ENTREES.slice(1).map((e) => entree(e.id, e.libelle, e.icone))}
      </nav>

      <nav className="flex flex-col gap-0.5 border-t border-slate-200 pt-2">
        {lien("theme", courant.libelle, courant.icone, false, () => setTheme(prochain.id), undefined, `${courant.libelle} (cliquer pour : ${prochain.id})`)}
        {lien("menu", reduit ? "Déplier le menu" : "Réduire le menu", reduit ? "left_panel_open" : "left_panel_close", false, basculer)}
        {entree("reglages", "Réglages", "settings")}
      </nav>

      <div className="mt-3 border-t border-slate-200 pt-3">
        <div className={`flex items-center gap-2 ${reduit ? "justify-center" : "px-1.5"}`} title={enLigne ? `Serveur actif sur ${actifs.map((a) => a.label.split(" ")[0]).join(", ")}` : "Serveur arrêté"}>
          <span className="relative shrink-0">
            <span className="flex h-7 w-7 items-center justify-center rounded-full bg-brand-50 text-brand">
              <Icone nom="dns" className="text-[16px]" />
            </span>
            <span className={`absolute -bottom-0.5 -right-0.5 h-2.5 w-2.5 rounded-full border-2 border-slate-50 ${!enLigne ? "bg-red-600" : enPause ? "bg-brand" : "bg-mint-700"}`} />
          </span>
          {!reduit && (
            <span className="min-w-0 flex-1">
              <span className="block truncate text-sm font-medium text-ink">{!enLigne ? "Serveur arrêté" : enPause ? "En pause" : "Serveur actif"}</span>
              <span className="block truncate font-mono text-xs text-slate">{enLigne ? `127.0.0.1 · ${actifs.map((a) => a.label.split(" ")[0]).join(" / ")}` : "aucun port à l'écoute"}</span>
            </span>
          )}
        </div>
      </div>
    </aside>
  );
}

export default function App() {
  const [section, setSection] = useState<Section>("historique");
  const [theme, setTheme] = useTheme();
  const maj = useMiseAJour();
  return (
    <div className="flex h-full flex-col bg-white">
      <Infobulles />
      <BarreTitre />
      <div className="flex min-h-0 flex-1">
        <Navigation section={section} onChoisir={setSection} theme={theme} setTheme={setTheme} />
        <main className="flex min-w-0 flex-1 flex-col overflow-y-auto px-5 pb-5 pt-0">
          {maj.maj && (
            <div role="status" className="mt-3 flex items-center gap-3 rounded-md bg-brand-50 p-3 text-sm">
              <Icone nom="system_update" className="text-[20px] text-brand" />
              <span className="flex-1">
                <b className="font-medium">Version {maj.maj.version} disponible.</b> {maj.enCours ? `Installation en cours${maj.pourcent !== null ? ` (${maj.pourcent} %)` : ""}… l'application va se relancer.` : "L'application se mettra à jour et se relancera toute seule."}
              </span>
              <button type="button" className="btn-primaire btn-petit shrink-0" disabled={maj.enCours} onClick={() => void maj.installer()}>
                {maj.enCours ? "Installation…" : "Mettre à jour"}
              </button>
            </div>
          )}
          <div className="flex w-full flex-1 flex-col">
            {section === "historique" && <Historique allerA={setSection} />}
            {section === "profils" && <Profils />}
            {section === "comptes" && <Comptes allerAuxReglages={() => setSection("reglages")} />}
            {section === "reglages" && <Reglages theme={theme} setTheme={setTheme} maj={maj} />}
          </div>
        </main>
      </div>
    </div>
  );
}

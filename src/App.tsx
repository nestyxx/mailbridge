import { History, KeyRound, Settings, Users } from "lucide-react";
import { useEffect, useState } from "react";
import { BarreTitre } from "./barre-titre";
import { Comptes } from "./comptes";
import { Historique } from "./historique";
import { Profils } from "./profils";
import { Reglages } from "./reglages";
import { useTheme, type PreferenceTheme } from "./theme";

type Onglet = "historique" | "profils" | "comptes" | "reglages";

const ONGLETS: { id: Onglet; libelle: string; icone: typeof History }[] = [
  { id: "historique", libelle: "Historique", icone: History },
  { id: "profils", libelle: "Profils", icone: Users },
  { id: "comptes", libelle: "Comptes", icone: KeyRound },
  { id: "reglages", libelle: "Réglages", icone: Settings },
];

const CLE_THEME = "mailbridge.theme";

export default function App() {
  const [onglet, setOnglet] = useState<Onglet>("historique");
  const [theme, setTheme] = useState<PreferenceTheme>(() => (localStorage.getItem(CLE_THEME) as PreferenceTheme | null) ?? "auto");
  useTheme(theme);
  useEffect(() => localStorage.setItem(CLE_THEME, theme), [theme]);

  return (
    <div className="flex h-full flex-col">
      <BarreTitre />
      <div className="flex min-h-0 flex-1 gap-3 px-3 pb-3">
        <nav className="flex w-[200px] shrink-0 flex-col gap-1 pt-1" aria-label="Navigation">
          {ONGLETS.map(({ id, libelle, icone: Icone }) => (
            <button key={id} className="nav-item" aria-current={onglet === id ? "page" : undefined} onClick={() => setOnglet(id)}>
              <Icone size={18} />
              {libelle}
            </button>
          ))}
        </nav>
        <main className="carte-info apparait min-w-0 flex-1 overflow-auto p-5" key={onglet}>
          {onglet === "historique" && <Historique />}
          {onglet === "profils" && <Profils />}
          {onglet === "comptes" && <Comptes allerAuxReglages={() => setOnglet("reglages")} />}
          {onglet === "reglages" && <Reglages theme={theme} setTheme={setTheme} />}
        </main>
      </div>
    </div>
  );
}

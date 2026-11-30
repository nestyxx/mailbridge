import { History, KeyRound, Settings, Users } from "lucide-react";
import { useState } from "react";
import { BarreTitre } from "./barre-titre";
import { useTheme, type PreferenceTheme } from "./theme";

type Onglet = "historique" | "profils" | "comptes" | "reglages";

const ONGLETS: { id: Onglet; libelle: string; icone: typeof History }[] = [
  { id: "historique", libelle: "Historique", icone: History },
  { id: "profils", libelle: "Profils", icone: Users },
  { id: "comptes", libelle: "Comptes", icone: KeyRound },
  { id: "reglages", libelle: "Réglages", icone: Settings },
];

export default function App() {
  const [onglet, setOnglet] = useState<Onglet>("historique");
  const [theme] = useState<PreferenceTheme>("auto");
  useTheme(theme);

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
          <h1 className="titre-serif mb-4 text-[28px] leading-tight">{ONGLETS.find((o) => o.id === onglet)?.libelle}</h1>
          <p className="text-[color:var(--color-doux)]">À venir.</p>
        </main>
      </div>
    </div>
  );
}

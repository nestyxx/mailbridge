import { useState, type CSSProperties } from "react";
import { BarreTitre } from "./barre-titre";
import { Comptes } from "./comptes";
import { Historique } from "./historique";
import { Icone } from "./icone";
import { Logo } from "./logo";
import { Profils } from "./profils";
import { Reglages } from "./reglages";
import { ACCENTS } from "./ui";

type Section = "historique" | "profils" | "comptes" | "reglages";

const ENTREES: { id: Section; libelle: string; icone: string }[] = [
  { id: "historique", libelle: "Historique", icone: "history" },
  { id: "profils", libelle: "Profils d'envoi", icone: "alternate_email" },
  { id: "comptes", libelle: "Comptes", icone: "account_circle" },
];

/** Left navigation built like the Softphone / Webgest one: light grey background, 36 px entries, coloured icon on hover and on the active entry. */
function Navigation({ section, onChoisir }: { section: Section; onChoisir: (s: Section) => void }) {
  const lien = (id: Section, libelle: string, icone: string) => (
    <button
      key={id}
      type="button"
      onClick={() => onChoisir(id)}
      aria-current={section === id ? "page" : undefined}
      className={`lien-nav${section === id ? " actif" : ""}`}
      style={{ "--accent": ACCENTS[id] } as CSSProperties}
    >
      <Icone nom={icone} className="text-[20px]" />
      <span className="truncate">{libelle}</span>
    </button>
  );
  return (
    <aside className="flex w-56 shrink-0 flex-col overflow-y-auto overflow-x-hidden border-r border-slate-100 bg-slate-50 px-3 py-4">
      <div className="mb-4 flex h-9 items-center gap-2 px-2">
        <Logo taille={24} />
        <span className="font-display text-[15px] font-semibold leading-none text-ink">MailBridge</span>
      </div>
      <nav className="flex flex-1 flex-col gap-0.5">{ENTREES.map((e) => lien(e.id, e.libelle, e.icone))}</nav>
      <nav className="flex flex-col gap-0.5 border-t border-slate-200 pt-2">{lien("reglages", "Réglages", "settings")}</nav>
    </aside>
  );
}

export default function App() {
  const [section, setSection] = useState<Section>("historique");
  return (
    <div className="flex h-full flex-col bg-white">
      <BarreTitre />
      <div className="flex min-h-0 flex-1">
        <Navigation section={section} onChoisir={setSection} />
        <main className="flex min-w-0 flex-1 flex-col overflow-y-auto px-6 pb-6 pt-0">
          <div className="flex w-full max-w-5xl flex-1 flex-col">
            {section === "historique" && <Historique />}
            {section === "profils" && <Profils />}
            {section === "comptes" && <Comptes allerAuxReglages={() => setSection("reglages")} />}
            {section === "reglages" && <Reglages />}
          </div>
        </main>
      </div>
    </div>
  );
}

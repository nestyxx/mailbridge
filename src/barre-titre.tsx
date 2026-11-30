import { Minus, Square, X } from "lucide-react";
import { dansTauri } from "./api";
import { Logo } from "./logo";

async function fenetre() {
  return (await import("@tauri-apps/api/window")).getCurrentWindow();
}

/**
 * Custom title bar (the window has no Windows frame): logo, name in serif, drag zone and window buttons.
 * Closing only hides the window: the app keeps running in the notification area, because the local SMTP server
 * must stay up for the accounting software.
 */
export function BarreTitre() {
  const dispo = dansTauri();
  return (
    <header data-tauri-drag-region className="flex h-10 shrink-0 select-none items-center justify-between pl-[21px]">
      <div className="pointer-events-none flex items-center gap-3">
        <Logo taille={16} />
        <span className="titre-serif relative top-[2px] text-[20px] leading-none">MailBridge</span>
      </div>
      {dispo && (
        <div className="flex h-full items-stretch">
          <button className="bouton-fenetre" aria-label="Réduire" title="Réduire" onClick={() => void fenetre().then((w) => w.minimize())}>
            <Minus size={16} />
          </button>
          <button className="bouton-fenetre" aria-label="Agrandir" title="Agrandir" onClick={() => void fenetre().then((w) => w.toggleMaximize())}>
            <Square size={13} />
          </button>
          <button
            className="bouton-fenetre bouton-fenetre-fermer"
            aria-label="Fermer (reste dans la zone de notification)"
            title="Fermer (MailBridge reste dans la zone de notification)"
            onClick={() => void fenetre().then((w) => w.close())}
          >
            <X size={16} />
          </button>
        </div>
      )}
    </header>
  );
}

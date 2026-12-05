import { dansTauri } from "./api";
import { Logo } from "./logo";

const GLYPHE = { fill: "none", stroke: "currentColor", strokeWidth: 1, strokeLinecap: "round", strokeLinejoin: "round", width: 10, height: 10, viewBox: "0 0 10 10", "aria-hidden": true } as const;

async function fenetre() {
  return (await import("@tauri-apps/api/window")).getCurrentWindow();
}

/**
 * Barre de titre intégrée (la fenêtre n'a pas le cadre de Windows), comme le Softphone : glisser pour déplacer, boutons de fenêtre à
 * droite. Fermer ne fait que cacher la fenêtre : le serveur SMTP local doit continuer de tourner dans la zone de notification.
 */
export function BarreTitre() {
  const bouton = "flex h-full w-11 items-center justify-center text-slate transition-colors hover:bg-slate-100 hover:text-ink";
  return (
    <div data-tauri-drag-region className="flex h-8 shrink-0 select-none items-center border-b border-slate-100 bg-slate-50 pl-3">
      <span className="pointer-events-none mr-2 flex">
        <Logo taille={16} />
      </span>
      <span className="pointer-events-none text-xs font-medium text-slate">MailBridge</span>
      {dansTauri() && (
        <div className="ml-auto flex h-full">
          <button type="button" className={bouton} onClick={() => void fenetre().then((w) => w.minimize())} aria-label="Réduire" title="Réduire">
            <svg {...GLYPHE}>
              <path d="M0.5 5h9" />
            </svg>
          </button>
          <button type="button" className={bouton} onClick={() => void fenetre().then((w) => w.toggleMaximize())} aria-label="Agrandir" title="Agrandir">
            <svg {...GLYPHE}>
              <rect x="0.5" y="0.5" width="9" height="9" rx="1.5" />
            </svg>
          </button>
          <button
            type="button"
            className={`${bouton} hover:!bg-red-600 hover:!text-white`}
            onClick={() => void fenetre().then((w) => w.close())}
            aria-label="Fermer (reste dans la zone de notification)"
            title="Fermer (MailBridge reste dans la zone de notification)"
          >
            <svg {...GLYPHE}>
              <path d="M0.5 0.5l9 9M9.5 0.5l-9 9" />
            </svg>
          </button>
        </div>
      )}
    </div>
  );
}

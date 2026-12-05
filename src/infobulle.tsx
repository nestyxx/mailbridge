import { useEffect, useState } from "react";

/**
 * Infobulles stylées pour toute l'application. Les infobulles natives (`title`) ne se stylent pas (et ignorent le thème sombre) : le
 * `title` de l'élément survolé ou ciblé est déplacé dans `data-infobulle` le temps de l'infobulle, puis remis.
 * Rien à faire dans les composants : continuer d'écrire `title="..."`.
 */
export function Infobulles() {
  const [tip, setTip] = useState<{ texte: string; x: number; y: number; dessous: boolean } | null>(null);

  useEffect(() => {
    let courant: HTMLElement | null = null;
    let minuteur: number | undefined;

    const rendre = () => {
      if (courant) {
        const t = courant.getAttribute("data-infobulle");
        if (t !== null) {
          courant.setAttribute("title", t);
          courant.removeAttribute("data-infobulle");
        }
        courant = null;
      }
      window.clearTimeout(minuteur);
      setTip(null);
    };

    const montrer = (el: HTMLElement) => {
      const texte = el.getAttribute("title");
      if (!texte) return;
      el.setAttribute("data-infobulle", texte);
      el.removeAttribute("title"); // cache l'infobulle native
      courant = el;
      minuteur = window.setTimeout(() => {
        const r = el.getBoundingClientRect();
        const dessous = r.top < 48;
        setTip({ texte, x: Math.min(Math.max(r.left + r.width / 2, 130), window.innerWidth - 130), y: dessous ? r.bottom + 6 : r.top - 6, dessous });
      }, 350);
    };

    const entrer = (e: Event) => {
      const el = (e.target as HTMLElement | null)?.closest?.("[title]") as HTMLElement | null;
      if (!el || el === courant) return;
      rendre();
      montrer(el);
    };
    const sortir = (e: Event) => {
      if (courant && !courant.contains((e as MouseEvent).relatedTarget as Node | null)) rendre();
    };

    document.addEventListener("mouseover", entrer);
    document.addEventListener("focusin", entrer);
    document.addEventListener("mouseout", sortir);
    document.addEventListener("focusout", rendre);
    document.addEventListener("mousedown", rendre);
    document.addEventListener("scroll", rendre, true);
    document.addEventListener("keydown", rendre);
    return () => {
      rendre();
      document.removeEventListener("mouseover", entrer);
      document.removeEventListener("focusin", entrer);
      document.removeEventListener("mouseout", sortir);
      document.removeEventListener("focusout", rendre);
      document.removeEventListener("mousedown", rendre);
      document.removeEventListener("scroll", rendre, true);
      document.removeEventListener("keydown", rendre);
    };
  }, []);

  if (!tip) return null;
  return (
    <div role="tooltip" className="infobulle" style={{ left: tip.x, top: tip.y, transform: `translate(-50%, ${tip.dessous ? "0" : "-100%"})` }}>
      {tip.texte}
    </div>
  );
}

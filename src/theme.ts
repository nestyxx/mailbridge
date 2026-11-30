import { useEffect, useLayoutEffect, useState } from "react";

/** User preference; "auto" follows the Windows theme. */
export type PreferenceTheme = "auto" | "clair" | "sombre";
export type ThemeResolu = "clair" | "sombre";

const requete = () => window.matchMedia("(prefers-color-scheme: light)");

/** Sets data-theme on <html> (the CSS tokens do the rest) and returns the theme actually applied. */
export function useTheme(preference: PreferenceTheme): ThemeResolu {
  const [systeme, setSysteme] = useState<ThemeResolu>(() => (requete().matches ? "clair" : "sombre"));
  useEffect(() => {
    const q = requete();
    const maj = () => setSysteme(q.matches ? "clair" : "sombre");
    q.addEventListener("change", maj);
    return () => q.removeEventListener("change", maj);
  }, []);
  const resolu = preference === "auto" ? systeme : preference;
  useLayoutEffect(() => {
    document.documentElement.dataset.theme = resolu;
  }, [resolu]);
  return resolu;
}

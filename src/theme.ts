import { useCallback, useEffect, useState } from "react";

/** Préférence de l'utilisateur ; « auto » suit le thème de Windows / macOS. */
export type PreferenceTheme = "auto" | "clair" | "sombre";
const CLE = "mailbridge.theme";

const sombreSysteme = () => window.matchMedia("(prefers-color-scheme: dark)").matches;

export function lirePreference(): PreferenceTheme {
  try {
    const v = localStorage.getItem(CLE);
    return v === "clair" || v === "sombre" ? v : "auto";
  } catch {
    return "auto";
  }
}

/** Pose data-theme="light|dark" sur <html> : les jetons CSS font le reste. Appelé avant le premier affichage (sans flash). */
export function appliquer(pref: PreferenceTheme): void {
  const sombre = pref === "sombre" || (pref === "auto" && sombreSysteme());
  document.documentElement.dataset.theme = sombre ? "dark" : "light";
}

export function useTheme(): [PreferenceTheme, (p: PreferenceTheme) => void] {
  const [pref, setPref] = useState<PreferenceTheme>(lirePreference);
  useEffect(() => {
    appliquer(pref);
    if (pref !== "auto") return;
    const q = window.matchMedia("(prefers-color-scheme: dark)");
    const maj = () => appliquer("auto");
    q.addEventListener("change", maj);
    return () => q.removeEventListener("change", maj);
  }, [pref]);
  const choisir = useCallback((p: PreferenceTheme) => {
    try {
      localStorage.setItem(CLE, p);
    } catch {
      /* stockage indisponible */
    }
    setPref(p);
  }, []);
  return [pref, choisir];
}

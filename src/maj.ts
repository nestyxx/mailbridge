import { useCallback, useEffect, useRef, useState } from "react";
import { dansTauri } from "./api";

export interface MiseAJour {
  version: string;
  notes: string;
}

/** Vérification 20 s après le lancement, puis toutes les 4 heures : même rythme que le Softphone. */
const PREMIER_CONTROLE_MS = 20_000;
const PERIODE_MS = 4 * 3600 * 1000;

/**
 * Les mises à jour sont des paquets signés publiés dans les releases GitHub du dépôt (la clé publique est dans tauri.conf.json) : l'application refuse
 * tout ce qui n'est pas signé avec notre clé. `verifier` sert aussi au bouton « Rechercher une mise à jour » des réglages.
 */
export function useMiseAJour() {
  const [maj, setMaj] = useState<MiseAJour | null>(null);
  const [enCours, setEnCours] = useState(false);
  const [pourcent, setPourcent] = useState<number | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const objet = useRef<{ downloadAndInstall: (cb: (e: { event: string; data?: { contentLength?: number; chunkLength?: number } }) => void) => Promise<void> } | null>(null);

  /** `manuel` : annoncer le résultat (même « à jour » ou « serveur injoignable »). Les vérifications automatiques restent silencieuses. */
  const verifier = useCallback(async (manuel = false): Promise<void> => {
    if (!dansTauri()) return;
    try {
      const { check } = await import("@tauri-apps/plugin-updater");
      const u = await check();
      if (u) {
        objet.current = u as never;
        setMaj({ version: u.version, notes: u.body ?? "" });
        if (manuel) setMessage(`Version ${u.version} disponible.`);
      } else {
        setMaj(null);
        if (manuel) setMessage("L'application est à jour.");
      }
    } catch {
      if (manuel) setMessage("Impossible de joindre le serveur de mises à jour.");
    }
  }, []);

  useEffect(() => {
    const t1 = setTimeout(() => void verifier(), PREMIER_CONTROLE_MS);
    const t2 = setInterval(() => void verifier(), PERIODE_MS);
    return () => {
      clearTimeout(t1);
      clearInterval(t2);
    };
  }, [verifier]);

  const installer = useCallback(async () => {
    if (!objet.current) return;
    setEnCours(true);
    try {
      let total = 0;
      let recu = 0;
      await objet.current.downloadAndInstall((e) => {
        if (e.event === "Started") total = e.data?.contentLength ?? 0;
        if (e.event === "Progress") {
          recu += e.data?.chunkLength ?? 0;
          if (total > 0) setPourcent(Math.round((recu / total) * 100));
        }
      });
      const { relaunch } = await import("@tauri-apps/plugin-process");
      await relaunch();
    } catch (e) {
      setEnCours(false);
      setMessage(typeof e === "string" ? e : "L'installation de la mise à jour a échoué.");
    }
  }, []);

  return { maj, enCours, pourcent, message, verifier, installer };
}

export type EtatMaj = ReturnType<typeof useMiseAJour>;

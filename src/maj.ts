import { useCallback, useEffect, useRef, useState } from "react";
import { dansTauri } from "./api";

export interface MiseAJour {
  version: string;
  notes: string;
}

/** Check 20 s after launch, then every 4 hours: same rhythm as the Softphone. */
const PREMIER_CONTROLE_MS = 20_000;
const PERIODE_MS = 4 * 3600 * 1000;

/**
 * Updates are signed packages published on the Arobase portal (the public key is in tauri.conf.json): the app refuses
 * anything not signed by our key. `verifier` is also used by the "Rechercher une mise à jour" button of the settings.
 */
export function useMiseAJour() {
  const [maj, setMaj] = useState<MiseAJour | null>(null);
  const [enCours, setEnCours] = useState(false);
  const [pourcent, setPourcent] = useState<number | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const objet = useRef<{ downloadAndInstall: (cb: (e: { event: string; data?: { contentLength?: number; chunkLength?: number } }) => void) => Promise<void> } | null>(null);

  /** `manuel`: report the outcome (even "up to date" or "server unreachable"). Automatic checks stay silent. */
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

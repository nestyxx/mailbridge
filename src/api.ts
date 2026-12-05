import { demoActif, demoAppel } from "./demo";

/**
 * Fine enveloppe autour des commandes Tauri. Hors de la coque Tauri (navigateur simple, `npm run web`), les appels sont rejetés, sauf en
 * mode démo (`/?demo`) qui fournit des données fictives pour relire et photographier l'interface.
 */
export const dansTauri = () => typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

export async function appeler<T>(commande: string, args?: Record<string, unknown>): Promise<T> {
  if (!dansTauri()) {
    if (demoActif()) return demoAppel(commande) as T;
    throw new Error("Hors de l'application");
  }
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<T>(commande, args);
}

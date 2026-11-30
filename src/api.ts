import { demoActif, demoAppel } from "./demo";

/**
 * Thin wrapper over Tauri commands. Outside the Tauri shell (plain browser, `npm run web`), calls reject, except in
 * demo mode (`/?demo`) which serves fictional data so the UI can be reviewed and screenshotted.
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

/**
 * Thin wrapper over Tauri commands. Outside the Tauri shell (plain browser, `npm run web`), calls reject: the UI
 * then shows its empty/offline state, which is enough to iterate on layout.
 */
export const dansTauri = () => typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

export async function appeler<T>(commande: string, args?: Record<string, unknown>): Promise<T> {
  if (!dansTauri()) throw new Error("Hors de l'application");
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<T>(commande, args);
}

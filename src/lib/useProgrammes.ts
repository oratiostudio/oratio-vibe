import { useCallback, useEffect, useState } from "react";
import { api } from "./api";
import type { Programme } from "./types";

/** The programme list, kept in the app's data folder. Saving replaces the whole list. */
export function useProgrammes() {
  const [list, setList] = useState<Programme[]>([]);
  const [error, setError] = useState<string | null>(null);
  const reload = useCallback(() => { api.programmes().then(setList, () => setList([])); }, []);
  useEffect(() => { reload(); }, [reload]);
  const save = async (next: Programme[]): Promise<boolean> => {
    try { setList(await api.saveProgrammes(next)); setError(null); return true; } catch (e) { setError(String((e as Error)?.message ?? e)); return false; }
  };
  return { list, error, save, reload };
}

import { useEffect, useState } from "react";

/** Préférence d'affichage mémorisée entre les sessions (localStorage, JSON). */
export function usePref<T>(key: string, init: T): [T, (v: T | ((p: T) => T)) => void] {
  const [v, setV] = useState<T>(() => {
    try {
      const raw = localStorage.getItem("nf_pref_" + key);
      return raw === null ? init : (JSON.parse(raw) as T);
    } catch {
      return init;
    }
  });
  useEffect(() => {
    try {
      localStorage.setItem("nf_pref_" + key, JSON.stringify(v));
    } catch {
      /* stockage indisponible : la préférence vaut pour la session */
    }
  }, [key, v]);
  return [v, setV];
}

/** Derniers cas ouverts ou enregistrés (chemins .nfcase, le plus récent d'abord). */
export function pushRecent(list: string[], path: string): string[] {
  return [path, ...list.filter((p) => p !== path)].slice(0, 8);
}

import { fmtCell, type ReportOptions, type Row, type TagEntry } from "./api";

export type Selection =
  | { kind: "cat"; ai: number; ci: number }
  | { kind: "timeline" }
  | { kind: "domains" }
  | { kind: "search"; term: string }
  | { kind: "flagged"; browser: string | null }
  | { kind: "search_terms" }
  | { kind: "stats" }
  | { kind: "ga" }
  | { kind: "histogram" }
  | { kind: "online"; types?: string[]; label?: string }
  | { kind: "keywords" }
  | { kind: "identity"; group?: string; type?: string }
  | { kind: "downloads" }
  | { kind: "geolocation" }
  | { kind: "vpn" }
  | { kind: "recovered" }
  | { kind: "crypto" }
  | { kind: "kwresults" }
  | { kind: "fxpasswords" }
  | { kind: "chrpasswords"; browser: string }
  | { kind: "medias" }
  | { kind: "ioc" }
  | { kind: "sync" }
  | { kind: "syncdevices" }
  | { kind: "cast" }
  | { kind: "topdomains" }
  | { kind: "sessions" }
  | { kind: "vssvanished" }
  | { kind: "limits" }
  | { kind: "darkweb" }
  | { kind: "opentabs" }
  | { kind: "extensions" }
  | { kind: "opentabs_live" }
  | { kind: "merged"; key: string; label: string }
  | { kind: "social"; app: string; label: string }
  | { kind: "uploads" }
  | { kind: "p2p" }
  | { kind: "comms" }
  | { kind: "heatmap" }
  | { kind: "media" }
  | { kind: "html" }
  | { kind: "tags" };

export interface KwList {
  name: string;
  words: string[];
}

export const BROWSER_PRESETS = [
  "Google Chrome",
  "Microsoft Edge",
  "Brave",
  "Opera",
  "Vivaldi",
  "Chromium",
  "Firefox",
  "Tor Browser",
  "Mi Browser",
  "Safari",
  "Internet Explorer / Edge Legacy",
];

/** Seule section qui accède à Internet : « Tout cocher » ne l'active pas. */
export const ONLINE_SECTION = "include_map";

// Sections du rapport et des exports (cases à cocher), hors résultats supplémentaires.
export const REPORT_SECTIONS: [Exclude<keyof ReportOptions, "only_tagged" | "include_views">, string][] = [
  ["include_tags", "Éléments marqués"],
  ["include_stats", "Statistiques"],
  ["include_histogram", "Histogramme"],
  ["include_timeline", "Timeline"],
  ["include_domains", "Domaines"],
  ["include_terms", "Termes recherchés"],
  ["include_online", "Services en ligne"],
  ["include_ga", "Cookies Google Analytics"],
  ["include_flagged", "Liens signalés"],
  ["include_identity", "Éléments d'identité (autofill)"],
  ["include_downloads", "Téléchargements"],
  ["include_geolocation", "Géolocalisations"],
  ["include_vpn", "VPN"],
  ["include_recovered", "Enregistrements supprimés (récupérés)"],
  ["include_crypto", "Crypto-actifs"],
  ["include_ioc", "Correspondances IOC"],
  ["include_sync", "Comptes synchronisés"],
  ["include_syncdevices", "Appareils synchronisés"],
  ["include_cast", "Appareils Cast (Media Router)"],
  ["include_top_domains", "Top des domaines visités"],
  ["include_social", "Réseaux sociaux / messageries"],
  ["include_cloud", "Stockage cloud"],
  ["include_darkweb", "Dark web (.onion / .i2p)"],
  ["include_medias", "Médias consultés"],
  ["include_passwords", "Mots de passe (Firefox déchiffrés, Chromium)"],
  ["include_kwresults", "Recherches par mots-clés"],
  ["include_extensions", "Extensions"],
  [ONLINE_SECTION, "Carte des géolocalisations (rapport HTML, chargée en ligne : envoie la zone à OpenStreetMap)"],
  ["include_heatmap", "Pattern of life (heatmap)"],
  ["include_details", "Détail par navigateur"],
];

export const DEFAULT_REPORT_OPTS: ReportOptions = {
  only_tagged: false,
  include_tags: true,
  include_stats: true,
  include_histogram: true,
  include_timeline: true,
  include_domains: true,
  include_terms: true,
  include_ga: true,
  include_online: true,
  include_flagged: true,
  include_details: true,
  include_identity: true,
  include_downloads: true,
  include_geolocation: true,
  include_vpn: true,
  include_recovered: true,
  include_crypto: true,
  include_ioc: true,
  include_sync: true,
  include_social: true,
  include_cloud: true,
  include_top_domains: true,
  include_darkweb: true,
  include_syncdevices: true,
  include_cast: true,
  include_medias: true,
  include_passwords: true,
  include_kwresults: true,
  include_extensions: true,
  include_heatmap: true,
  include_map: false,
  include_views: [],
};

// listes de mots-clés forensiques par défaut (l'utilisateur peut les éditer)
export const DEFAULT_KW_LISTS: KwList[] = [
  { name: "Anonymat / Dark web", words: ["onion", "tor browser", "tails", "i2p", "vpn", "proxy", "monero", "mixer", "tumbler", "dread", "hidden service"] },
  { name: "Stockage & partage", words: ["mega.nz", "dropbox", "wetransfer", "torrent", "magnet:", "utorrent", "qbittorrent", "uptobox", "1fichier", "rapidgator"] },
  { name: "Piratage / outils", words: ["crack", "keygen", "serial", "warez", "nulled", "exploit", "malware", "keylogger", "phishing", "metasploit", "cobalt strike"] },
  { name: "Paiement / fraude", words: ["carding", "cvv", "fullz", "bank log", "skimmer", "dumps", "western union"] },
  { name: "Messageries chiffrées", words: ["signal", "telegram", "wickr", "threema", "session messenger", "protonmail", "tutanota"] },
  { name: "Armes", words: ["arme", "pistolet", "munition", "silencieux", "glock", "kalachnikov"] },
  { name: "Stupéfiants", words: ["cannabis", "cocaine", "mdma", "ecstasy", "heroine", "lsd", "amphetamine", "stupefiant"] },
];

export function loadKwLists(): KwList[] {
  try {
    const raw = localStorage.getItem("nf_kwlists");
    if (raw) return JSON.parse(raw);
  } catch {
    /* ignore */
  }
  return DEFAULT_KW_LISTS;
}

export interface View {
  title: string;
  sha: string;
  columns: string[];
  rows: Row[];
  /** Résultat partiel : texte du bandeau affiché au-dessus du tableau. */
  note?: string | null;
}

export const THEMES = ["sombre", "clair", "contraste"] as const;
export const TAG_PRESETS: { name: string; color: string }[] = [
  { name: "À retenir", color: "#f59e0b" },
  { name: "Preuve", color: "#ef4444" },
  { name: "Suspect", color: "#a855f7" },
  { name: "À écarter", color: "#64748b" },
  { name: "À vérifier", color: "#3b82f6" },
];

// signature stable d'une ligne (independante du fuseau), pour le marquage
export function rowSig(r: Row, columns: string[]): string {
  return columns
    .map((c) => {
      const cell = r.values[c];
      if (!cell || cell.t === "null") return "";
      return `${cell.t}:${"v" in cell ? cell.v : ""}`;
    })
    .join("␟");
}
// colonnes et lignes d'une liste de marquages (vues « Éléments marqués » et
// « Recherches / mots-clés » restreintes aux éléments marqués)
export const TAG_COLUMNS = [
  "Marqueur",
  "Navigateur",
  "Source (chemin)",
  "Date fichier",
  "Taille",
  "Élément",
  "Note",
  "Marqué le",
];
// origines de marquage rattachées à la vue Résultats (recherches)
export const KW_ORIGINS = ["kw", "search"];
// catégories métier des éléments d'identité (types produits par le moteur) ;
// tout type non listé tombe dans « Autres »
export const IDENT_GROUPS: { key: string; label: string; icon: string; types: string[] }[] = [
  { key: "paiement", label: "Moyens de paiement", icon: "💳", types: ["Carte bancaire", "IBAN / banque", "Banque"] },
  { key: "telephone", label: "Téléphones", icon: "📞", types: ["Telephone"] },
  { key: "email", label: "Emails", icon: "✉️", types: ["Email"] },
  { key: "adresse", label: "Adresses", icon: "🏠", types: ["Adresse"] },
  { key: "civil", label: "Identité civile", icon: "🪪", types: ["Nom / Prenom", "Date de naissance"] },
  { key: "secu", label: "Sécurité sociale", icon: "🛡️", types: ["Securite sociale (NIR)", "Securite sociale"] },
  { key: "vehicule", label: "Véhicules", icon: "🚗", types: ["Immatriculation", "Vehicule / immatriculation"] },
];
export const IDENT_OTHER = { key: "autres", label: "Autres", icon: "📁" };
export function identGroupOf(type: string): string {
  const g = IDENT_GROUPS.find((x) => x.types.includes(type));
  return g ? g.key : IDENT_OTHER.key;
}
// origine d'après la vue où l'on marque (recherche globale, mots-clés, Résultats)
export function viewOrigin(kind: string | undefined): string {
  if (kind === "keywords" || kind === "kwresults") return "kw";
  if (kind === "search") return "search";
  return "";
}
// origine d'un marquage : celle enregistrée, sinon déduite du titre de la vue
// d'origine (marquages faits avant l'enregistrement de l'origine)
export function tagOrigin(t: TagEntry): string {
  if (t.origin) return t.origin;
  const c = t.context ?? "";
  if (c.startsWith("Recherche :")) return "search";
  if (c.startsWith("Recherche par mots-clés") || c.startsWith("Recherches / mots-clés")) return "kw";
  return "";
}
export function tagRows(list: TagEntry[]): { columns: string[]; rows: Row[] } {
  const rows: Row[] = list.map((t) => ({
    values: {
      Marqueur: { t: "text", v: t.label },
      Navigateur: { t: "text", v: t.browser },
      "Source (chemin)": { t: "text", v: t.path },
      "Date fichier": t.modified != null ? { t: "time", v: t.modified } : { t: "null" },
      Taille: t.size != null ? { t: "int", v: t.size } : { t: "null" },
      Élément: { t: "text", v: t.summary },
      Note: { t: "text", v: t.note },
      "Marqué le": { t: "text", v: t.when },
      _sig: { t: "text", v: t.sig },
      _couleur: { t: "text", v: t.color },
    },
    raw: [],
  }));
  return { columns: TAG_COLUMNS, rows };
}
// nombre de correspondances réelles (hors ligne « aucun résultat »)
export function countHits(rows: Row[]): number {
  return rows.filter((r) => cellText(r.values["Valeur"]) !== "(aucun résultat)").length;
}

export function rowSummary(r: Row, columns: string[], tz: string): string {
  // Conserve l'intégralité des colonnes visibles de la ligne (et non les 3
  // premières seulement) afin qu'un marquage retienne tout le résultat —
  // notamment la valeur et le terme trouvé lors d'une recherche par mots-clés.
  return columns
    .filter((c) => !c.startsWith("_"))
    .map((c) => {
      const v = fmtCell(r.values[c], tz);
      return v ? `${c}: ${v}` : "";
    })
    .filter(Boolean)
    .join(" — ")
    .slice(0, 600);
}
export function cellText(c: Row["values"][string] | undefined): string {
  return c && c.t === "text" ? c.v : "";
}
// pastille navigateur (couleur de marque + initiale) — pas de logo (droits)
export function browserBadge(name: string): { bg: string; ch: string } {
  const n = name.toLowerCase();
  if (n.includes("chrome")) return { bg: "#4285F4", ch: "C" };
  if (n.includes("edge legacy") || n.includes("internet explorer"))
    return { bg: "#1EBBEE", ch: "e" };
  if (n.includes("edge")) return { bg: "#0E7FC1", ch: "E" };
  if (n.includes("firefox")) return { bg: "#FF7139", ch: "F" };
  if (n.includes("brave")) return { bg: "#FB542B", ch: "B" };
  if (n.includes("opera")) return { bg: "#FF1B2D", ch: "O" };
  if (n.includes("vivaldi")) return { bg: "#EF3939", ch: "V" };
  if (n.includes("safari")) return { bg: "#1B88CA", ch: "S" };
  if (n.includes("chromium")) return { bg: "#6E7D8A", ch: "c" };
  // Logiciels P2P
  if (n.includes("emule")) return { bg: "#2E6DB4", ch: "e" };
  if (n.includes("shareaza")) return { bg: "#3C8D2F", ch: "S" };
  if (n.includes("qbittorrent")) return { bg: "#2F67BA", ch: "q" };
  if (n === "session") return { bg: "#00A86B", ch: "S" };
  if (n.startsWith("fichiers")) return { bg: "#64748b", ch: "t" };
  if (n.includes("µtorrent")) return { bg: "#76B83F", ch: "µ" };
  if (n.includes("bittorrent")) return { bg: "#E0483C", ch: "B" };
  if (n.includes("transmission")) return { bg: "#B5121B", ch: "T" };
  if (n.includes("wire") || n.includes("vuze") || n.includes("deluge")) return { bg: "#8E44AD", ch: "P" };
  return { bg: "#64748b", ch: "?" };
}
// identité d'une ligne pour le marquage : signature réelle portée par la ligne
// (vue « Éléments marqués ») sinon signature calculée depuis ses valeurs
// ordre des colonnes mémorisé par jeu de colonnes (persiste entre les sessions)
export function readColOrder(sig: string, n: number): number[] | null {
  try {
    const all = JSON.parse(localStorage.getItem("nf_colorder") || "{}") as Record<string, number[]>;
    const p = all[sig];
    if (!Array.isArray(p) || p.length !== n) return null;
    const seen = new Set(p);
    return seen.size === n && p.every((i) => Number.isInteger(i) && i >= 0 && i < n) ? p : null;
  } catch {
    return null;
  }
}
export function writeColOrder(sig: string, perm: number[]) {
  try {
    const all = JSON.parse(localStorage.getItem("nf_colorder") || "{}") as Record<string, number[]>;
    all[sig] = perm;
    localStorage.setItem("nf_colorder", JSON.stringify(all));
  } catch {
    /* stockage indisponible : l'ordre reste pour la session */
  }
}

export function sigOf(r: Row, columns: string[]): string {
  const s = r.values["_sig"];
  if (s && s.t === "text") return s.v;
  return rowSig(r, columns);
}
// millisecondes d'une ligne = premiere cellule de type temps
export function rowTimeMs(r: Row): number | null {
  for (const k in r.values) {
    const cell = r.values[k];
    if (cell && cell.t === "time") return cell.v;
  }
  return null;
}

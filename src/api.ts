import { invoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";

export type Cell =
  | { t: "text"; v: string }
  | { t: "int"; v: number }
  | { t: "time"; v: number }
  | { t: "null" };

export interface Row {
  values: Record<string, Cell>;
  raw: [string, string][];
}

export interface CatMeta {
  name: string;
  count: number;
}

export interface Overview {
  evidence: string;
  browser: string;
  kind: string;
  sha256: string;
  path: string;
  size: number;
  modified: number | null;
  version: string | null;
  installed: number | null;
  notes: string[];
  categories: CatMeta[];
}

export interface ViewData {
  columns: string[];
  rows: Row[];
}

export interface Category {
  name: string;
  columns: string[];
  rows: Row[];
}

/** Vue dont le résultat peut être partiel : `note` s'affiche en bandeau. */
export type NotedView = ViewData & { note: string | null };

export interface LoadSummary {
  loaded: number;
  errors: string[];
}

export interface SubItem {
  label: string;
  count: number;
  kind: "cat" | "flagged";
  ai: number | null;
  ci: number | null;
  browser: string | null;
}
export interface SubGroup {
  name: string;
  items: SubItem[];
  /** Compte Windows, quand le navigateur en a plusieurs. */
  user: string | null;
}
export interface BrowserGroup {
  browser: string;
  subs: SubGroup[];
  /** Logiciel P2P (bloc « P2P » du volet), avec version et date d'installation. */
  p2p: boolean;
  /** Logiciel de communication (bloc « Communications » du volet). */
  comm: boolean;
  /** Traces système Windows (bloc « Activité Windows » du volet). */
  system: boolean;
  version: string | null;
  installed: number | null;
}

export interface TagEntry {
  sig: string;
  label: string;
  color: string;
  note: string;
  context: string;
  summary: string;
  when: string;
  browser: string;
  path: string;
  modified: number | null;
  size: number | null;
  origin?: string;
}

export interface SourceSpec {
  scelle: string;
  kind: "fichiers" | "dossier" | "e01" | "mobile" | "cache" | "auto";
  paths: string[];
  deep: boolean;
  added_ms: number;
  /** Recherche .onion dans pagefile.sys / swapfile.sys (images). */
  swap?: boolean;
}

export interface OpenedCase {
  case: CaseInfo;
  summary: LoadSummary;
  warnings: string[];
}

export interface CaseInfo {
  numero: string;
  examinateur: string;
  service: string;
  notes: string;
}

export interface ReportOptions {
  only_tagged: boolean;
  include_tags: boolean;
  include_stats: boolean;
  include_histogram: boolean;
  include_timeline: boolean;
  include_domains: boolean;
  include_terms: boolean;
  include_ga: boolean;
  include_online: boolean;
  include_flagged: boolean;
  include_details: boolean;
  include_identity: boolean;
  include_downloads: boolean;
  include_geolocation: boolean;
  include_vpn: boolean;
  include_recovered: boolean;
  include_crypto: boolean;
  include_ioc: boolean;
  include_sync: boolean;
  include_social: boolean;
  include_cloud: boolean;
  include_top_domains: boolean;
  include_darkweb: boolean;
  include_syncdevices: boolean;
  include_cast: boolean;
  include_medias: boolean;
  include_passwords: boolean;
  include_kwresults: boolean;
  include_extensions: boolean;
  include_heatmap: boolean;
  include_map: boolean;
  /** Résultats supplémentaires cochés (clés de exportViewChoices). */
  include_views: string[];
}

export interface KwItem {
  word: string;
  list: string;
}

export interface MediaItem {
  name: string;
  mime: string;
  size: number;
  data: string; // base64
}

export interface HtmlResource {
  kind: string;
  url: string;
}
export interface HtmlItem {
  name: string;
  title: string;
  size: number;
  source: string;
  resources: HtmlResource[];
}

export const api = {
  addPaths: (paths: string[]) => invoke<LoadSummary>("add_paths", { paths }),
  addFolder: (folder: string) => invoke<LoadSummary>("add_folder", { folder }),
  autodetect: () => invoke<LoadSummary>("autodetect"),
  version: () => invoke<string>("version"),
  cacheMedia: (folder: string) => invoke<MediaItem[]>("cache_media", { folder }),
  saveMedia: (path: string, data: string) =>
    invoke<void>("save_media", { path, data }),
  cacheHtml: (folder: string) => invoke<HtmlItem[]>("cache_html", { folder }),
  addCache: (folder: string) => invoke<LoadSummary>("add_cache", { folder }),
  clear: () => invoke<void>("clear"),
  overview: () => invoke<Overview[]>("overview"),
  setBrowser: (ai: number, browser: string) =>
    invoke<void>("set_browser", { ai, browser }),
  category: (ai: number, ci: number) =>
    invoke<Category | null>("category", { ai, ci }),
  timeline: (noisy: boolean) => invoke<ViewData>("timeline", { noisy }),
  domains: (noisy: boolean) => invoke<ViewData>("domains", { noisy }),
  search: (term: string) => invoke<ViewData>("search", { term }),
  /** Dernière visite : [date, true = cette page / false = autre page du domaine]. */
  lastVisit: (origin: [number, number, number] | null, path: string, url: string) =>
    invoke<[number, boolean] | null>("last_visit", { origin, path, url }),
  browserGroups: () => invoke<BrowserGroup[]>("browser_groups"),
  flagged: (browser: string | null) =>
    invoke<ViewData>("flagged", { browser }),
  searchTerms: () => invoke<ViewData>("search_terms"),
  stats: () => invoke<ViewData>("stats"),
  gaCookies: () => invoke<ViewData>("ga_cookies"),
  histogram: () => invoke<ViewData>("histogram"),
  onlineServices: () => invoke<ViewData>("online_services"),
  keywordSearch: (keywords: KwItem[]) =>
    invoke<ViewData>("keyword_search", { keywords }),
  identity: () => invoke<ViewData>("identity"),
  downloads: () => invoke<ViewData>("downloads"),
  geolocation: () => invoke<ViewData>("geolocation"),
  vpn: () => invoke<ViewData>("vpn"),
  recovered: () => invoke<ViewData>("recovered"),
  crypto: () => invoke<ViewData>("crypto"),
  kwResults: () => invoke<ViewData>("kw_results_view"),
  iocLoad: (path: string) => invoke<NotedView>("ioc_load", { path }),
  iocResults: () => invoke<NotedView>("ioc_results_view"),
  resultsCounts: () => invoke<Record<string, number>>("results_counts"),
  chromiumPasswords: () => invoke<NotedView>("chromium_passwords"),
  exportSqlite: (path: string, tz: string, noisy: boolean, options?: ReportOptions) =>
    invoke<{ artefacts: number; categories: number; lignes: number; bibliotheque: number }>(
      "export_sqlite",
      { path, tz, noisy, options: options ?? null }
    ),
  exportTimesketch: (path: string) => invoke<number>("export_timesketch", { path }),
  viewedMedia: () => invoke<ViewData>("viewed_media"),
  mediaThumbnails: (folder: string, urls: string[]) =>
    invoke<{ url: string; mime: string; data: string }[]>("media_thumbnails", { folder, urls }),
  firefoxPasswords: (masterPassword: string, dir?: string | null) =>
    invoke<NotedView>("firefox_passwords", { masterPassword, dir: dir ?? null }),
  syncAccounts: () => invoke<ViewData>("sync_accounts"),
  syncDevices: () => invoke<ViewData>("sync_devices"),
  castDevices: () => invoke<ViewData>("cast_devices"),
  topDomains: () => invoke<ViewData>("top_domains"),
  browsingSessions: () => invoke<ViewData>("browsing_sessions"),
  vssVanished: () => invoke<ViewData>("vss_vanished"),
  limitsView: () => invoke<ViewData>("limits_view"),
  darkweb: () => invoke<ViewData>("darkweb"),
  openTabs: () => invoke<ViewData>("open_tabs"),
  extensions: () => invoke<ViewData>("extensions"),
  stillOpenTabs: () => invoke<ViewData>("still_open_tabs"),
  exportResultsXlsx: (path: string, tz: string, options: ReportOptions) =>
    invoke<number>("export_results_xlsx", { path, tz, options }),
  exportViewChoices: () => invoke<[string, string][]>("export_view_choices"),
  uploadsView: () => invoke<ViewData>("uploads_view"),
  p2pView: () => invoke<ViewData>("p2p_view"),
  commsView: () => invoke<ViewData>("comms_view"),
  socialView: (app: string) => invoke<ViewData>("social_view", { app }),
  mergedView: (key: string) => invoke<ViewData>("merged_view", { key }),
  addSource: (spec: SourceSpec) => invoke<LoadSummary>("add_source", { spec }),
  listSources: () => invoke<SourceSpec[]>("list_sources"),
  saveCase: (path: string, caseInfo: CaseInfo) => invoke<void>("save_case", { path, case: caseInfo }),
  openCase: (path: string) => invoke<OpenedCase>("open_case", { path }),
  quit: () => invoke<void>("quit"),
  cancelLoad: () => invoke<void>("cancel_load"),
  pathIsDir: (path: string) => invoke<boolean>("path_is_dir", { path }),
  heatmap: (tz: string) => invoke<ViewData>("heatmap", { tz }),
  loadE01: (path: string) => invoke<LoadSummary>("load_e01", { path }),
  openUrl: (url: string) => openUrl(url),
  sha256Of: (path: string) => invoke<string>("sha256_of", { path }),
  setTag: (entry: TagEntry) => invoke<void>("set_tag", { entry }),
  setTags: (entries: TagEntry[]) => invoke<void>("set_tags", { entries }),
  removeTag: (sig: string) => invoke<void>("remove_tag", { sig }),
  removeTags: (sigs: string[]) => invoke<void>("remove_tags", { sigs }),
  listTags: () => invoke<TagEntry[]>("list_tags"),
  saveTags: (path: string) => invoke<void>("save_tags", { path }),
  loadTags: (path: string) => invoke<TagEntry[]>("load_tags", { path }),
  exportCategory: (
    ai: number,
    ci: number,
    path: string,
    tz: string,
    format: string
  ) => invoke<void>("export_category", { ai, ci, path, tz, format }),
  exportView: (
    view: string,
    term: string | null,
    noisy: boolean,
    path: string,
    tz: string,
    format: string
  ) => invoke<void>("export_view", { view, term, noisy, path, tz, format }),
  exportReport: (
    path: string,
    tz: string,
    noisy: boolean,
    caseInfo: CaseInfo,
    options: ReportOptions,
    identityPick: Record<string, string>[] = []
  ) =>
    invoke<void>("export_report", {
      path,
      tz,
      noisy,
      case: caseInfo,
      options,
      identityPick,
    }),
  exportReportPdf: (
    path: string,
    tz: string,
    noisy: boolean,
    caseInfo: CaseInfo,
    options: ReportOptions,
    identityPick: Record<string, string>[] = []
  ) =>
    invoke<void>("export_report_pdf", {
      path,
      tz,
      noisy,
      case: caseInfo,
      options,
      identityPick,
    }),
};

export function fmtCell(cell: Cell | undefined, tz: string): string {
  if (!cell || cell.t === "null") return "";
  if (cell.t === "text") return cell.v;
  if (cell.t === "int") return String(cell.v);
  // time : millisecondes Unix UTC
  const d = new Date(cell.v);
  if (isNaN(d.getTime())) return "";
  if (tz === "Local") {
    const p = (n: number) => String(n).padStart(2, "0");
    return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(
      d.getHours()
    )}:${p(d.getMinutes())}:${p(d.getSeconds())} (local)`;
  }
  return d.toISOString().replace("T", " ").slice(0, 19) + " UTC";
}

/** Colonne de taille en octets (« Taille », « Taille (o) », « Recu (o) », « Total (o) »). */
export function isSizeCol(col: string): boolean {
  return /^(taille|recu|reçu|total)( \(o\))?$/i.test(col);
}

/** Taille lisible : 512 octets, 1,5 Ko, 3,2 Mo, 1,1 Go (base 1024, comme l'Explorateur Windows). */
export function fmtSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) return String(bytes);
  if (bytes < 1024) return `${bytes} octet${bytes > 1 ? "s" : ""}`;
  const units = ["Ko", "Mo", "Go", "To"];
  let v = bytes / 1024;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v.toLocaleString("fr-FR", { maximumFractionDigits: v < 10 ? 2 : 1 })} ${units[i]}`;
}

/** Valeur affichée d'une cellule dans une colonne : tailles en Ko / Mo / Go. */
export function fmtColCell(col: string, cell: Cell | undefined, tz: string): string {
  return cell && cell.t === "int" && isSizeCol(col) ? fmtSize(cell.v) : fmtCell(cell, tz);
}

/** En-tête affiché : l'unité « (o) » disparaît puisque les tailles sont converties. */
export function colLabel(col: string): string {
  return isSizeCol(col) ? col.replace(/\s*\(o\)$/, "") : col;
}

export function cellSortKey(cell: Cell | undefined): string | number {
  if (!cell || cell.t === "null") return "";
  if (cell.t === "time" || cell.t === "int") return cell.v;
  return cell.v.toLowerCase();
}

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { open, save, message, ask } from "@tauri-apps/plugin-dialog";
import { listen } from "@tauri-apps/api/event";
import {
  api,
  cellSortKey,
  fmtCell,
  fmtColCell,
  colLabel,
  type BrowserGroup,
  type CaseInfo,
  type HtmlItem,
  type KwItem,
  type MediaItem,
  type Overview,
  type ReportOptions,
  type Row,
  type SourceSpec,
  type SubGroup,
  type SubItem,
  type TagEntry,
} from "./api";

type MenuItem = "sep" | [string, () => unknown, string?];
// Extensions proposées dans les sélecteurs d'images (et reconnues au glisser-déposer).
const IMAGE_EXTS = ["E01", "Ex01", "L01", "001", "raw", "dd", "img", "vhd", "vhdx", "avhd", "avhdx", "ad1"];
import { getCurrentWindow } from "@tauri-apps/api/window";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { NavTree, type NavGroup, type NavNode } from "./components/NavTree";
import { Welcome } from "./components/Welcome";
import { MoreSentinel } from "./components/MoreSentinel";
import { pushRecent, usePref } from "./prefs";
import { GeoMap } from "./components/GeoMap";
import { TimelineBrush, type TLEvent } from "./components/TimelineBrush";
import { HelpModal } from "./components/help";
import { Modal, modalOpen } from "./components/Modal";
import { KeywordModal } from "./components/KeywordModal";
import { HtmlViewModal } from "./components/HtmlViewModal";
import {
  BROWSER_PRESETS, DEFAULT_REPORT_OPTS, IDENT_GROUPS, IDENT_OTHER, KW_ORIGINS, ONLINE_SECTION, REPORT_SECTIONS,
  TAG_PRESETS, THEMES, browserBadge, cellText, countHits, identGroupOf, loadKwLists, readColOrder, rowSummary,
  rowTimeMs, sigOf, tagOrigin, tagRows, viewOrigin, writeColOrder,
  type KwList, type Selection, type View,
} from "./model";

export function App() {
  const [over, setOver] = useState<Overview[]>([]);
  const [groups, setGroups] = useState<BrowserGroup[]>([]);
  // Colonne Résultats : tout bloc qui a des sous-lignes est fermé par défaut.
  // État de dépliage mémorisé entre les sessions (clés « open: » : blocs navigateurs dépliés).
  const [collapsedArr, setCollapsedArr] = usePref<string[]>("collapsed", [
    "identity",
    ...IDENT_GROUPS.map((g) => "identity:" + g.key),
    "passwords",
    "res:opentabs",
    "res:typed",
    "res:engagement",
    "res:social",
  ]);
  const collapsed = useMemo(() => new Set(collapsedArr), [collapsedArr]);
  const toggleCollapsed = (k: string) =>
    setCollapsedArr((prev) => (prev.includes(k) ? prev.filter((x) => x !== k) : [...prev, k]));
  const [sel, setSel] = useState<Selection | null>(null);
  const [view, setView] = useState<View | null>(null);
  const [theme, setTheme] = usePref<string>("theme", "clair");
  const [tz, setTz] = usePref<string>("tz", "Local");
  const [noisy, setNoisy] = usePref<boolean>("noisy", false);
  const [showEmpty, setShowEmpty] = usePref<boolean>("showEmpty", false);
  const [navWidth, setNavWidth] = usePref<number>("navWidth", 320);
  const [recent, setRecent] = usePref<string[]>("recent", []);
  const [caseFile, setCaseFile] = useState<string>("");
  const [sources, setSources] = useState<SourceSpec[]>([]);
  const [navQuery, setNavQuery] = useState<string>("");
  // Ligne courante (clavier) et ancre de sélection Maj+clic, en index de `displayed`.
  const [cursor, setCursor] = useState<number | null>(null);
  const [anchor, setAnchor] = useState<number | null>(null);
  // « Aller à l'emplacement » : index demandé, puis ligne à montrer une fois la vue chargée.
  const gotoIdx = useRef<number | null>(null);
  const gotoRow = useRef<Row | null>(null);
  const loadedSel = useRef<Selection | null>(null);
  const filterRef = useRef<HTMLInputElement>(null);
  const navRef = useRef<HTMLDivElement>(null);
  const [filter, setFilter] = useState<string>("");
  const [dateFrom, setDateFrom] = useState<string>("");
  const [dateTo, setDateTo] = useState<string>("");
  // Timeline interactive (vue Chronologie) : fenêtre de zoom + sélection.
  const [timeWin, setTimeWin] = useState<[number, number] | null>(null);
  const [timeSel, setTimeSel] = useState<[number, number] | null>(null);
  const [tags, setTags] = useState<TagEntry[]>([]);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [ctxMenu, setCtxMenu] = useState<{ x: number; y: number; row: Row } | null>(null);
  const [tagModalRows, setTagModalRows] = useState<Row[] | null>(null);
  const [kwLists, setKwLists] = useState<KwList[]>(loadKwLists);
  const [kwQuery, setKwQuery] = useState<KwItem[]>([]);
  const [showKw, setShowKw] = useState<boolean>(false);
  const [showReportOpts, setShowReportOpts] = useState<boolean>(false);
  // Résultats supplémentaires proposables à l'export (clé, titre), tous cochés par défaut.
  const [viewChoices, setViewChoices] = useState<[string, string][]>([]);
  useEffect(() => {
    api.exportViewChoices()
      .then((c) => {
        setViewChoices(c);
        setReportOpts((o) => ({ ...o, include_views: c.map(([k]) => k) }));
      })
      .catch(() => {});
  }, []);
  const [reportOpts, setReportOpts] = useState<ReportOptions>(DEFAULT_REPORT_OPTS);
  // Éléments d'identité retenus (sélectionnés) pour insertion dans le rapport.
  const [identityPick, setIdentityPick] = useState<Record<string, string>[]>([]);
  // Menu déroulant « Export » (CSV / XLSX / Rapport).
  const [menu, setMenu] = useState<string | null>(null);
  const [srcForm, setSrcForm] = useState<SourceSpec | null>(null);
  const [media, setMedia] = useState<MediaItem[]>([]);
  const [zoomMedia, setZoomMedia] = useState<MediaItem | null>(null);
  const [thumbs, setThumbs] = useState<Record<string, { mime: string; data: string }>>({});
  const [htmls, setHtmls] = useState<HtmlItem[]>([]);
  const [htmlView, setHtmlView] = useState<HtmlItem | null>(null);
  const [gsearch, setGsearch] = useState<string>("");
  // Compteurs « trouvés » de la vue Résultats : correspondances de mots-clés
  // (session) et de recherches globales (par terme, session).
  const [kwFound, setKwFound] = useState<number>(0);
  const [searchFound, setSearchFound] = useState<Record<string, number>>({});
  // Nombre d'éléments de chaque entrée de la colonne Résultats (moteur).
  // Accord pour charger le fond de carte en ligne (valable pour la session).
  const [mapOnline, setMapOnline] = useState(false);
  const [resCounts, setResCounts] = useState<Record<string, number>>({});
  // Nombre d'éléments d'identité par type (sous-catégories de la colonne Résultats).
  const [identCounts, setIdentCounts] = useState<Record<string, number>>({});
  // Déchiffrement des mots de passe Firefox (NSS).
  const [fxPwd, setFxPwd] = useState<string>("");
  const [fxDir, setFxDir] = useState<string | null>(null);
  const [showFxPrompt, setShowFxPrompt] = useState<boolean>(false);
  const [fxPromptVal, setFxPromptVal] = useState<string>("");
  const [sortCol, setSortCol] = useState<string | null>(null);
  const [colPerm, setColPerm] = useState<{ sig: string; perm: number[] }>({ sig: "", perm: [] });
  const [colFilters, setColFilters] = useState<Record<string, string>>({});
  const [dragInfo, setDragInfo] = useState<{ from: number; at: number } | null>(null);
  const thRefs = useRef<(HTMLTableCellElement | null)[]>([]);
  const dragRef = useRef<{ from: number; startX: number; active: boolean; to: number } | null>(null);
  const dragDoneRef = useRef(false);
  const [sortAsc, setSortAsc] = useState<boolean>(true);
  const [detail, setDetail] = useState<Row | null>(null);
  const [tagLabel, setTagLabel] = useState<string>(TAG_PRESETS[0].name);
  const [tagColor, setTagColor] = useState<string>(TAG_PRESETS[0].color);
  const [tagNote, setTagNote] = useState<string>("");
  const [showCase, setShowCase] = useState<boolean>(false);
  const [showHelp, setShowHelp] = useState<boolean>(false);
  const [showSources, setShowSources] = useState<boolean>(false);
  const [browserDraft, setBrowserDraft] = useState<Record<number, string>>({});
  const [appVersion, setAppVersion] = useState<string>("");
  const [caseInfo, setCaseInfo] = useState<CaseInfo>({
    numero: "",
    examinateur: "",
    service: "",
    notes: "",
  });

  const scrollRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    document.documentElement.setAttribute("data-theme", theme);
  }, [theme]);

  const refreshResCounts = useCallback(() => {
    api.resultsCounts().then(setResCounts).catch(() => {});
    api
      .identity()
      .then((v) => {
        const c: Record<string, number> = {};
        for (const r of v.rows) {
          const t = cellText(r.values["Type"]) || "Autre";
          c[t] = (c[t] ?? 0) + 1;
        }
        setIdentCounts(c);
      })
      .catch(() => {});
  }, []);

  const refreshOverview = useCallback(async () => {
    try {
      const [ov, gr] = await Promise.all([api.overview(), api.browserGroups()]);
      setOver(ov);
      setGroups(gr);
      refreshResCounts();
      api.listSources().then(setSources).catch(() => {});
    } catch (e) {
      const txt = e instanceof Error ? e.message : String(e);
      await message(txt, { title: "NavForensics — erreur", kind: "error" });
    }
  }, []);

  useEffect(() => {
    refreshOverview();
    api.listTags().then(setTags).catch(() => {});
    api.version().then(setAppVersion).catch(() => {});
    api.kwResults().then((v) => setKwFound(countHits(v.rows))).catch(() => {});
  }, [refreshOverview]);

  // index des signatures marquees + acces par signature
  const tagBySig = useMemo(() => {
    const m = new Map<string, TagEntry>();
    for (const t of tags) m.set(t.sig, t);
    return m;
  }, [tags]);

  // persistance des listes de mots-cles
  useEffect(() => {
    try {
      localStorage.setItem("nf_kwlists", JSON.stringify(kwLists));
    } catch {
      /* ignore */
    }
  }, [kwLists]);

  // reinitialise la selection et ferme le menu contextuel en changeant de vue
  useEffect(() => {
    setSelected(new Set());
    setCtxMenu(null);
  }, [sel]);

  const loadView = useCallback(async () => {
    if (!sel) {
      setView(null);
      return;
    }
    // Tri et filtres remis à zéro seulement en changeant de vue : un rechargement
    // de la même vue (ex. après un marquage) garde tri, filtres et position.
    if (sel !== loadedSel.current) {
      loadedSel.current = sel;
      setSortCol(null);
      setColFilters({});
    }
    try {
      if (sel.kind === "cat") {
        const ri = gotoIdx.current;
        gotoIdx.current = null;
        const c = await api.category(sel.ai, sel.ci);
        if (c) {
          if (ri !== null) gotoRow.current = c.rows[ri] ?? null;
          setView({
            title: `${over[sel.ai]?.evidence ?? ""} — ${c.name}`,
            sha: over[sel.ai]?.sha256 ?? "",
            columns: c.columns,
            rows: c.rows,
          });
        }
      } else if (sel.kind === "timeline") {
        const v = await api.timeline(noisy);
        setView({ title: "Timeline unifiée", sha: "— (fusion)", ...v });
      } else if (sel.kind === "domains") {
        const v = await api.domains(noisy);
        setView({ title: "Regroupement par domaine", sha: "—", ...v });
      } else if (sel.kind === "search") {
        const v = await api.search(sel.term);
        setSearchFound((prev) => ({ ...prev, [sel.term]: v.rows.length }));
        setView({ title: `Recherche : « ${sel.term} »`, sha: "—", ...v });
      } else if (sel.kind === "flagged") {
        const v = await api.flagged(sel.browser);
        setView({
          title: sel.browser
            ? `Liens signalés — ${sel.browser}`
            : "Liens signalés — tous navigateurs",
          sha: "—",
          ...v,
        });
      } else if (sel.kind === "search_terms") {
        const v = await api.searchTerms();
        setView({ title: "Termes recherchés", sha: "—", ...v });
      } else if (sel.kind === "stats") {
        const v = await api.stats();
        setView({ title: "Statistiques", sha: "—", ...v });
      } else if (sel.kind === "ga") {
        const v = await api.gaCookies();
        setView({ title: "Cookies Google Analytics", sha: "—", ...v });
      } else if (sel.kind === "histogram") {
        const v = await api.histogram();
        setView({ title: "Histogramme d'activité (UTC)", sha: "—", ...v });
      } else if (sel.kind === "media" || sel.kind === "html") {
        setView(null); // galerie / pages HTML rendues séparément
      } else if (sel.kind === "online") {
        const v = await api.onlineServices();
        const ty = sel.types;
        if (ty) {
          const rows = v.rows.filter((r) => ty.includes(cellText(r.values["Type"])));
          setView({ title: sel.label ?? "Services en ligne", sha: "—", columns: v.columns, rows });
        } else {
          setView({ title: "Services en ligne (cloud / webmail / réseaux)", sha: "—", ...v });
        }
      } else if (sel.kind === "identity") {
        const v = await api.identity();
        let rows = v.rows;
        let title = "Éléments d'identité (autofill)";
        if (sel.type) {
          const t = sel.type;
          rows = rows.filter((r) => cellText(r.values["Type"]) === t);
          title = `Éléments d'identité — ${t}`;
        } else if (sel.group) {
          const g = sel.group;
          rows = rows.filter((r) => identGroupOf(cellText(r.values["Type"])) === g);
          const lbl = IDENT_GROUPS.find((x) => x.key === g)?.label ?? IDENT_OTHER.label;
          title = `Éléments d'identité — ${lbl}`;
        }
        setView({ title, sha: "—", columns: v.columns, rows });
      } else if (sel.kind === "downloads") {
        const v = await api.downloads();
        setView({ title: "Téléchargements", sha: "—", ...v });
      } else if (sel.kind === "geolocation") {
        const v = await api.geolocation();
        setView({ title: "Géolocalisations / adresses recherchées", sha: "—", ...v });
      } else if (sel.kind === "vpn") {
        const v = await api.vpn();
        setView({ title: "VPN / anonymiseurs", sha: "—", ...v });
      } else if (sel.kind === "recovered") {
        const v = await api.recovered();
        setView({ title: "Enregistrements supprimés (récupérés)", sha: "—", ...v });
      } else if (sel.kind === "crypto") {
        const v = await api.crypto();
        setView({ title: "Crypto-actifs", sha: "—", ...v });
      } else if (sel.kind === "kwresults") {
        // Résultats : uniquement les éléments marqués issus de la recherche par
        // mots-clés ou de la recherche globale.
        const picked = tags.filter((t) => KW_ORIGINS.includes(tagOrigin(t)));
        const { columns, rows } = tagRows(picked);
        setView({
          title: `Recherches / mots-clés — éléments marqués (${picked.length})`,
          sha: "—",
          columns,
          rows,
        });
      } else if (sel.kind === "fxpasswords") {
        const v = await api.firefoxPasswords(fxPwd, fxDir);
        refreshResCounts();
        setView({ title: "Mots de passe Firefox (déchiffrés)", sha: "—", ...v });
      } else if (sel.kind === "chrpasswords") {
        const v = await api.chromiumPasswords();
        const rows = v.rows.filter((r) => cellText(r.values["Navigateur"]) === sel.browser);
        refreshResCounts();
        setView({
          title: `Mots de passe ${sel.browser} (${rows.length})`,
          sha: "—",
          columns: v.columns,
          rows,
          note: v.note,
        });
      } else if (sel.kind === "medias") {
        const v = await api.viewedMedia();
        setView({
          title: `Médias consultés (${v.rows.length})`,
          sha: "—",
          ...v,
        });
      } else if (sel.kind === "ioc") {
        const v = await api.iocResults();
        setView({ title: "Correspondances IOC", sha: "—", ...v });
      } else if (sel.kind === "sync") {
        const v = await api.syncAccounts();
        setView({ title: "Comptes synchronisés", sha: "—", ...v });
      } else if (sel.kind === "syncdevices") {
        const v = await api.syncDevices();
        setView({ title: "Appareils synchronisés (Sync Data)", sha: "—", ...v });
      } else if (sel.kind === "limits") {
        const v = await api.limitsView();
        setView({
          title: v.rows.length ? "Limites rencontrées — ce que l'outil n'a pas pu lire, ou a lu en partie" : "Aucune limite signalée par l'outil",
          sha: "—",
          ...v,
        });
      } else if (sel.kind === "vssvanished") {
        const v = await api.vssVanished();
        setView({ title: "Présent dans un cliché VSS, absent aujourd'hui", sha: "—", ...v });
      } else if (sel.kind === "sessions") {
        const v = await api.browsingSessions();
        setView({ title: "Sessions de navigation (tous navigateurs)", sha: "—", ...v });
      } else if (sel.kind === "topdomains") {
        const v = await api.topDomains();
        setView({ title: "Top des domaines visités (tous navigateurs)", sha: "—", ...v });
      } else if (sel.kind === "opentabs") {
        const v = await api.openTabs();
        setView({ title: "Derniers onglets ouverts (sessions, tous navigateurs)", sha: "—", ...v });
      } else if (sel.kind === "darkweb") {
        const v = await api.darkweb();
        setView({ title: "Dark web — adresses .onion / .i2p", sha: "—", ...v });
      } else if (sel.kind === "cast") {
        const v = await api.castDevices();
        setView({ title: "Appareils Cast découverts (Media Router)", sha: "—", ...v });
      } else if (sel.kind === "extensions") {
        const v = await api.extensions();
        setView({ title: "Extensions installées", sha: "—", ...v });
      } else if (sel.kind === "opentabs_live") {
        const v = await api.stillOpenTabs();
        setView({ title: "Onglets encore ouverts (dernière session de chaque profil)", sha: "—", ...v });
      } else if (sel.kind === "uploads") {
        const v = await api.uploadsView();
        setView({ title: "Envois de fichiers (uploads) — Fort : dossier choisi pour un envoi ; Moyen : page d'envoi ; Indice : lien de partage, espace personnel", sha: "—", ...v });
      } else if (sel.kind === "p2p") {
        const v = await api.p2pView();
        setView({ title: "Logiciels P2P — synthèse de tous les artefacts (version, installation, élément, date)", sha: "—", ...v });
      } else if (sel.kind === "comms") {
        const v = await api.commsView();
        setView({ title: "Logiciels de communication — une ligne par compte (version, installation, première et dernière activité, volumes)", sha: "—", ...v });
      } else if (sel.kind === "social") {
        const v = await api.socialView(sel.app);
        setView({ title: `${sel.label} — compte, contacts, profils, conversations, fichiers`, sha: "—", ...v });
      } else if (sel.kind === "merged") {
        const v = await api.mergedView(sel.key);
        setView({ title: sel.label, sha: "—", ...v });
      } else if (sel.kind === "heatmap") {
        const v = await api.heatmap(tz);
        const zone = tz === "Local" ? "heure locale" : "UTC";
        setView({ title: `Pattern of life (jour × heure, ${zone})`, sha: "—", ...v });
      } else if (sel.kind === "keywords") {
        const v = await api.keywordSearch(kwQuery);
        // met à jour le compteur « trouvés » de la vue Résultats
        const acc = await api.kwResults().catch(() => null);
        if (acc) setKwFound(countHits(acc.rows));
        setView({
          title: `Recherche par mots-clés (${kwQuery.length} termes)`,
          sha: "—",
          ...v,
        });
      } else if (sel.kind === "tags") {
        const { columns, rows } = tagRows(tags);
        setView({ title: `Éléments marqués (${tags.length})`, sha: "—", columns, rows });
      }
    } catch (e) {
      const txt = e instanceof Error ? e.message : String(e);
      refreshResCounts();
      await message(txt, { title: "NavForensics — erreur", kind: "error" });
    }
  }, [sel, noisy, over, tags, kwQuery, tz, fxPwd, fxDir]);

  useEffect(() => {
    loadView();
  }, [loadView]);

  // pre-remplit le marqueur/la note a l'ouverture du detail d'une ligne
  useEffect(() => {
    if (detail && view) {
      const ex = tagBySig.get(sigOf(detail, view.columns));
      setTagLabel(ex?.label ?? TAG_PRESETS[0].name);
      setTagColor(ex?.color ?? TAG_PRESETS[0].color);
      setTagNote(ex?.note ?? "");
    }
  }, [detail, view, tagBySig]);

  // affiche toute erreur backend au lieu de laisser la promesse echouer en silence
  const reportError = async (e: unknown) => {
    const txt = e instanceof Error ? e.message : String(e);
    refreshResCounts(); // une source illisible rejoint les limites rencontrées
    await message(txt, { title: "NavForensics — erreur", kind: "error" });
  };

  // Fenêtre de progression des chargements longs (événement "load-progress" du backend).
  const [progress, setProgress] = useState<
    { title: string; message: string; done: number; total: number; start: number; cancelling?: boolean } | null
  >(null);
  const [, setTick] = useState(0);
  useEffect(() => {
    if (!progress) return;
    const id = setInterval(() => setTick((t) => t + 1), 1000);
    return () => clearInterval(id);
  }, [progress !== null]);
  // Les raccourcis clavier restent actifs sous la modale : un seul chargement à la fois.
  const busy = useRef(false);
  const withProgress = async <T,>(title: string, job: () => Promise<T>): Promise<T> => {
    if (busy.current) throw new Error("Un chargement est déjà en cours.");
    busy.current = true;
    setProgress({ title, message: "", done: 0, total: 0, start: Date.now() });
    const unlisten = await listen<{ message: string; done: number; total: number }>("load-progress", (e) =>
      setProgress((p) => (p ? { ...p, ...e.payload } : p)),
    );
    try {
      return await job();
    } finally {
      unlisten();
      setProgress(null);
      busy.current = false;
    }
  };

  const summary = async (s: { loaded: number; errors: string[] }) => {
    let msg = `${s.loaded} base(s) chargée(s).`;
    if (s.errors.length) {
      msg += `\n\n${s.errors.length} ignorée(s) :\n` + s.errors.slice(0, 12).join("\n");
      await message(msg, { title: "NavForensics", kind: "warning" });
    }
  };

  const addFiles = async () => {
    try {
      const picked = await open({ multiple: true, title: "Bases de navigateur" });
      if (!picked) return;
      await loadFilePaths(Array.isArray(picked) ? picked : [picked]);
    } catch (e) {
      await reportError(e);
    }
  };
  const loadFilePaths = async (paths: string[]) => {
    try {
      await summary(await withProgress("Chargement des fichiers…", () => api.addPaths(paths)));
      await refreshOverview();
    } catch (e) {
      await reportError(e);
    }
  };
  const loadE01 = async () => {
    try {
      const picked = await open({
        multiple: true,
        title: "Image forensique (E01, brute, VHD / VHDX, AD1)",
        filters: [
          { name: "Images (E01, brutes, VHD / VHDX, AD1)", extensions: IMAGE_EXTS },
          { name: "Tous les fichiers", extensions: ["*"] },
        ],
      });
      if (!picked) return;
      // Fenêtre « Ajouter une source » préremplie : elle porte la case « Analyse approfondie ».
      const paths = Array.isArray(picked) ? picked : [picked];
      setSrcForm({ scelle: paths[0]?.split(/[\\/]/).pop() ?? "", kind: "e01", paths, deep: false, added_ms: 0 });
    } catch (e) {
      await reportError(e);
    }
  };
  const loadImagePaths = async (paths: string[]) => {
    try {
      const s = await withProgress(paths.length > 1 ? `Chargement de ${paths.length} images…` : "Chargement de l'image…", async () => {
        const all = { loaded: 0, errors: [] as string[] };
        for (const p of paths) {
          const r = await api.loadE01(p);
          all.loaded += r.loaded;
          all.errors.push(...r.errors);
        }
        return all;
      });
      await summary(s);
      await refreshOverview();
    } catch (e) {
      await reportError(e);
    }
  };
  const loadIoc = async () => {
    try {
      const picked = await open({
        multiple: false,
        title: "Liste de surveillance (IOC) — un indicateur par ligne",
      });
      if (!picked) return;
      const path = Array.isArray(picked) ? picked[0] : picked;
      const v = await api.iocLoad(path);
      refreshResCounts();
      setSel({ kind: "ioc" });
      await message(`${v.rows.length} correspondance(s) trouvée(s).${v.note ? "\n\n" + v.note : ""}`, {
        title: "NavForensics",
      });
    } catch (e) {
      await reportError(e);
    }
  };
  const addFolder = async () => {
    try {
      const dir = await open({ directory: true, title: "Dossier à scanner" });
      if (dir && !Array.isArray(dir)) await loadFolderPath(dir);
    } catch (e) {
      await reportError(e);
    }
  };
  const loadFolderPath = async (dir: string) => {
    try {
      await summary(await withProgress("Chargement du dossier…", () => api.addFolder(dir)));
      await refreshOverview();
    } catch (e) {
      await reportError(e);
    }
  };
  const pickSourcePaths = async (spec: SourceSpec) => {
    const picked =
      spec.kind === "dossier" || spec.kind === "cache"
        ? await open({ directory: true, multiple: true, title: "Dossier(s) de la source" })
        : await open({
            multiple: true,
            title: spec.kind === "e01" ? "Image(s) du scellé (E01, brute, VHD / VHDX, AD1)" : spec.kind === "mobile" ? "Extraction(s) téléphone (UFED .zip, UFDR, GrayKey .zip)" : "Fichiers du scellé",
            filters:
              spec.kind === "e01"
                ? [
                    { name: "Images (E01, brutes, VHD / VHDX, AD1)", extensions: IMAGE_EXTS },
                    { name: "Tous les fichiers", extensions: ["*"] },
                  ]
                : spec.kind === "mobile"
                  ? [
                      { name: "Extractions téléphone (.zip, .ufdr)", extensions: ["zip", "ufdr"] },
                      { name: "Tous les fichiers", extensions: ["*"] },
                    ]
                  : undefined,
          });
    if (!picked) return;
    const paths = Array.isArray(picked) ? picked : [picked];
    const first = paths[0]?.split(/[\\/]/).pop() ?? "";
    setSrcForm({ ...spec, paths, scelle: spec.scelle || first });
  };
  const submitSource = async () => {
    if (!srcForm) return;
    const spec = srcForm;
    setSrcForm(null);
    try {
      await summary(await withProgress(`Source « ${spec.scelle} »…`, () => api.addSource(spec)));
      await refreshOverview();
    } catch (e) {
      await reportError(e);
    }
  };
  const saveCaseFile = async () => {
    try {
      const path = await save({ title: "Enregistrer le cas", filters: [{ name: "Cas NavForensics", extensions: ["nfcase"] }] });
      if (!path) return;
      await api.saveCase(path, caseInfo);
      setCaseFile(path);
      setRecent((r) => pushRecent(r, path));
      await message("Cas enregistré.", { title: "NavForensics" });
    } catch (e) {
      await reportError(e);
    }
  };
  const openCaseFile = async () => {
    const picked = await open({ multiple: false, title: "Ouvrir un cas", filters: [{ name: "Cas NavForensics", extensions: ["nfcase"] }] }).catch(() => null);
    if (picked && !Array.isArray(picked)) await openCasePath(picked);
  };
  const openCasePath = async (picked: string) => {
    try {
      const r = await withProgress("Ouverture du cas…", () => api.openCase(picked));
      setCaseFile(picked);
      setRecent((l) => pushRecent(l, picked));
      setCaseInfo(r.case);
      setTags(await api.listTags());
      await summary(r.summary);
      if (r.warnings.length) {
        await message("Contrôle des sources :\n" + r.warnings.slice(0, 20).join("\n"), { title: "NavForensics", kind: "warning" });
      }
      await refreshOverview();
    } catch (e) {
      await reportError(e);
    }
  };
  const addCache = async () => {
    try {
      const dir = await open({ directory: true, title: "Dossier de cache (carving)" });
      if (!dir || Array.isArray(dir)) return;
      await summary(await withProgress("Lecture du cache…", () => api.addCache(dir)));
      await refreshOverview();
    } catch (e) {
      await reportError(e);
    }
  };
  const autodetectRun = async () => {
    try {
      await summary(await withProgress("Auto-détection (ce poste)…", () => api.autodetect()));
      await refreshOverview();
    } catch (e) {
      await reportError(e);
    }
  };
  const applyBrowser = async (ai: number) => {
    const val = (browserDraft[ai] ?? over[ai]?.browser ?? "").trim();
    if (!val) return;
    try {
      await api.setBrowser(ai, val);
      await refreshOverview();
    } catch (e) {
      await reportError(e);
    }
  };
  const loadMedia = async () => {
    try {
      const dir = await open({
        directory: true,
        title: "Dossier de cache / profil (images & vidéos)",
      });
      if (!dir || Array.isArray(dir)) return;
      const [items, pages] = await Promise.all([api.cacheMedia(dir), api.cacheHtml(dir)]);
      setMedia(items);
      setHtmls(pages);
      setSel({ kind: items.length > 0 ? "media" : "html" });
      if (items.length === 0 && pages.length === 0)
        await message("Aucune image, vidéo ou page HTML détectée dans ce dossier.", {
          title: "NavForensics",
        });
    } catch (e) {
      await reportError(e);
    }
  };
  const loadThumbs = async () => {
    try {
      const dir = await open({
        directory: true,
        title: "Dossier de cache / profil (vignettes des médias consultés)",
      });
      if (!dir || Array.isArray(dir)) return;
      const urls = (view?.rows ?? []).map((r) => cellText(r.values["URL"])).filter(Boolean);
      const items = await api.mediaThumbnails(dir, urls);
      const map: Record<string, { mime: string; data: string }> = {};
      for (const it of items) map[it.url] = { mime: it.mime, data: it.data };
      setThumbs(map);
      if (items.length === 0)
        await message("Aucune image ou vidéo associée à une URL dans ce dossier.", {
          title: "NavForensics",
        });
    } catch (e) {
      await reportError(e);
    }
  };
  const saveMediaItem = async (m: MediaItem) => {
    try {
      const ext = m.mime.split("/")[1] || "bin";
      const path = await save({
        defaultPath: m.name + "." + ext,
        filters: [{ name: m.mime, extensions: [ext] }],
      });
      if (!path) return;
      await api.saveMedia(path, m.data);
      await message("Média exporté : " + path, { title: "NavForensics" });
    } catch (e) {
      await reportError(e);
    }
  };
  const clearAll = async () => {
    try {
      const ok = await ask("Vider tous les éléments chargés ?", {
        title: "Confirmation",
        kind: "warning",
      });
      if (!ok) return;
      await api.clear();
      setSel(null);
      setView(null);
      setCaseFile("");
      await refreshOverview();
    } catch (e) {
      await reportError(e);
    }
  };

  const runSearch = () => {
    const t = gsearch.trim();
    if (t) setSel({ kind: "search", term: t });
  };

  const openItem = (it: SubItem) => {
    if (it.kind === "cat" && it.ai !== null && it.ci !== null) {
      setSel({ kind: "cat", ai: it.ai, ci: it.ci });
    } else if (it.kind === "flagged") {
      setSel({ kind: "flagged", browser: it.browser });
    }
  };

  // filtre + tri cote client
  const displayed = useMemo<Row[]>(() => {
    if (!view) return [];
    let rows = view.rows;
    const colF = Object.entries(colFilters).filter(([, v]) => v.trim());
    if (colF.length) {
      rows = rows.filter((r) =>
        colF.every(([c, v]) => fmtColCell(c, r.values[c], tz).toLowerCase().includes(v.trim().toLowerCase()))
      );
    }
    const f = filter.trim().toLowerCase();
    if (f) {
      rows = rows.filter((r) =>
        view.columns.some((c) => fmtCell(r.values[c], tz).toLowerCase().includes(f))
      );
    }
    // filtre par plage de dates, dans le fuseau affiché (sans « Z » : heure locale) ;
    // les lignes sans date sont conservées
    const z = tz === "UTC" ? "Z" : "";
    const fromMs = dateFrom ? Date.parse(dateFrom + "T00:00:00" + z) : null;
    const toMs = dateTo ? Date.parse(dateTo + "T23:59:59.999" + z) : null;
    if (fromMs !== null || toMs !== null) {
      rows = rows.filter((r) => {
        const ms = rowTimeMs(r);
        if (ms === null) return true;
        if (fromMs !== null && ms < fromMs) return false;
        if (toMs !== null && ms > toMs) return false;
        return true;
      });
    }
    // sélection de la timeline interactive (toutes vues datées) ; timeSel est
    // remis à zéro à chaque changement de vue, donc filtrer dès qu'il est posé.
    if (timeSel) {
      const [a, b] = timeSel;
      rows = rows.filter((r) => {
        const ms = rowTimeMs(r);
        return ms !== null && ms >= a && ms <= b;
      });
    }
    if (sortCol) {
      rows = [...rows].sort((a, b) => {
        const ka = cellSortKey(a.values[sortCol]);
        const kb = cellSortKey(b.values[sortCol]);
        let r = 0;
        if (ka < kb) r = -1;
        else if (ka > kb) r = 1;
        return sortAsc ? r : -r;
      });
    }
    return rows;
  }, [view, filter, tz, sortCol, sortAsc, dateFrom, dateTo, sel, timeSel, colFilters]);

  // ordre d'affichage des colonnes : permutation des indices de view.columns
  const viewSig = useMemo(() => (view ? view.columns.join("\u0001") : ""), [view]);
  const order = useMemo<number[]>(() => {
    if (!view) return [];
    if (colPerm.sig === viewSig && colPerm.perm.length === view.columns.length) return colPerm.perm;
    return view.columns.map((_, i) => i);
  }, [view, viewSig, colPerm]);
  useEffect(() => {
    if (!view) return;
    const saved = readColOrder(viewSig, view.columns.length);
    setColPerm({ sig: viewSig, perm: saved ?? view.columns.map((_, i) => i) });
  }, [viewSig]); // eslint-disable-line react-hooks/exhaustive-deps
  const orderRef = useRef<number[]>([]);
  const sigRef = useRef<string>("");
  orderRef.current = order;
  sigRef.current = viewSig;

  // glisser-déposer des en-têtes (bouton gauche maintenu)
  useEffect(() => {
    const onMove = (e: MouseEvent) => {
      const d = dragRef.current;
      if (!d) return;
      // Bouton relâché hors de la fenêtre (mouseup jamais reçu) : abandon, sinon le
      // déplacement resterait armé et le geste suivant (même un redimensionnement) déplacerait des colonnes.
      if ((e.buttons & 1) === 0) {
        dragRef.current = null;
        setDragInfo(null);
        document.body.style.userSelect = "";
        return;
      }
      if (!d.active) {
        if (Math.abs(e.clientX - d.startX) <= 5) return;
        d.active = true;
        document.body.style.userSelect = "none";
      }
      const n = orderRef.current.length;
      let j = n;
      for (let k = 0; k < n; k++) {
        const el = thRefs.current[k];
        if (!el) continue;
        const r = el.getBoundingClientRect();
        if (e.clientX < r.left + r.width / 2) {
          j = k;
          break;
        }
      }
      d.to = j;
      setDragInfo({ from: d.from, at: j });
    };
    const onUp = () => {
      const d = dragRef.current;
      dragRef.current = null;
      setDragInfo(null);
      document.body.style.userSelect = "";
      if (!d || !d.active) return;
      dragDoneRef.current = true;
      setTimeout(() => (dragDoneRef.current = false), 0);
      const to = d.to > d.from ? d.to - 1 : d.to;
      if (to === d.from) return;
      const next = orderRef.current.slice();
      const [moved] = next.splice(d.from, 1);
      next.splice(to, 0, moved);
      setColPerm({ sig: sigRef.current, perm: next });
      writeColOrder(sigRef.current, next);
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
    return () => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };
  }, []);

  // largeurs « naturelles » (selon le nom de colonne)
  // Dépend des seuls noms de colonnes : un rechargement de la même vue (ex. après
  // un marquage) ne doit pas écraser les largeurs réglées par l'utilisateur.
  const colsKey = view ? view.columns.join("\u0001") : "";
  const defaultWidths = useMemo<number[]>(() => {
    if (!colsKey) return [];
    return colsKey.split("\u0001").map((c) => Math.min(Math.max(c.length * 9, 110), 420));
  }, [colsKey]);

  // largeur disponible du tableau (suivie en temps réel pour l'auto-ajustement)
  const [availW, setAvailW] = useState(0);
  useEffect(() => {
    const el = scrollRef.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setAvailW(el.clientWidth));
    ro.observe(el);
    setAvailW(el.clientWidth);
    return () => ro.disconnect();
  }, []);

  // largeurs de base : étirées pour remplir la fenêtre quand elles tiennent,
  // sinon largeurs naturelles (défilement horizontal). S'applique à tous les onglets.
  const baseWidths = useMemo<number[]>(() => {
    if (defaultWidths.length === 0) return defaultWidths;
    const natural = defaultWidths.reduce((a, b) => a + b, 0);
    const target = availW > 2 ? availW - 2 : natural;
    if (natural <= 0 || target <= natural) return defaultWidths;
    const k = target / natural;
    const arr = defaultWidths.map((w) => Math.floor(w * k));
    const diff = target - arr.reduce((a, b) => a + b, 0);
    if (arr.length) arr[arr.length - 1] += diff;
    return arr;
  }, [defaultWidths, availW]);

  // largeurs effectives, redimensionnables par l'utilisateur
  const [colW, setColW] = useState<number[]>([]);
  useEffect(() => {
    setColW(baseWidths);
  }, [baseWidths]);
  const widths = colW.length === baseWidths.length ? colW : baseWidths;
  const totalWidth = useMemo(() => widths.reduce((a, b) => a + b, 0), [widths]);

  // Évènements datés de la vue courante (pour la timeline interactive, sur
  // toutes les vues qui portent des dates : chronologie, historiques, visites,
  // termes recherchés, téléchargements, etc.).
  const allEvents = useMemo<TLEvent[]>(() => {
    if (!view) return [];
    const out: TLEvent[] = [];
    for (const r of view.rows) {
      const ms = rowTimeMs(r);
      if (ms == null) continue;
      const ty = r.values["Type"];
      out.push({ t: ms, type: ty && ty.t === "text" ? ty.v : "Consultations" });
    }
    return out;
  }, [view]);
  const timeExtent = useMemo<[number, number] | null>(() => {
    if (allEvents.length === 0) return null;
    let lo = allEvents[0].t;
    let hi = allEvents[0].t;
    for (const e of allEvents) {
      if (e.t < lo) lo = e.t;
      if (e.t > hi) hi = e.t;
    }
    if (hi <= lo) hi = lo + 86400000;
    return [lo, hi];
  }, [allEvents]);
  // Vues sans timeline (visualisation propre ou sans date par ligne).
  const TL_EXCLUDE = ["heatmap", "media", "domains", "stats", "histogram", "sync", "extensions", "cast"];
  const showTimeline = !!timeExtent && !TL_EXCLUDE.includes(sel?.kind ?? "");
  // Réinitialise zoom et sélection en changeant de vue.
  useEffect(() => {
    setTimeWin(null);
    setTimeSel(null);
  }, [sel]);

  // Points pour la carte Leaflet (vue « Points géolocalisés »).
  const geoPoints = useMemo(() => {
    if (sel?.kind !== "geolocation" || !view) return [];
    return displayed
      .map((r) => {
        const lat = parseFloat(cellText(r.values["Latitude"]));
        const lon = parseFloat(cellText(r.values["Longitude"]));
        const label =
          cellText(r.values["Valeur"]) || "";
        const url = cellText(r.values["Carte (OSM)"]) || cellText(r.values["URL"]);
        return { lat, lon, label, url };
      })
      .filter((p) => Number.isFinite(p.lat) && Number.isFinite(p.lon));
  }, [sel, view, displayed]);

  // glisser le bord droit d'un en-tete pour redimensionner la colonne
  const resizing = useRef<{ idx: number; startX: number; startW: number } | null>(null);
  const onResizeMove = useCallback((e: MouseEvent) => {
    const r = resizing.current;
    if (!r) return;
    // Bouton relâché hors de la fenêtre : fin du redimensionnement.
    if ((e.buttons & 1) === 0) {
      resizing.current = null;
      document.body.style.cursor = "";
      document.body.style.userSelect = "";
      return;
    }
    const w =Math.max(50, r.startW + (e.clientX - r.startX));
    setColW((prev) => {
      const base = prev.slice();
      base[r.idx] = w;
      return base;
    });
  }, []);
  const onResizeEnd = useCallback(() => {
    resizing.current = null;
    document.body.style.cursor = "";
    document.body.style.userSelect = "";
    window.removeEventListener("mousemove", onResizeMove);
    window.removeEventListener("mouseup", onResizeEnd);
  }, [onResizeMove]);
  const onResizeStart = useCallback(
    (e: React.MouseEvent, idx: number) => {
      e.preventDefault();
      e.stopPropagation();
      dragRef.current = null; // un déplacement de colonne resté armé ne doit pas s'y ajouter
      resizing.current = { idx, startX: e.clientX, startW: widths[idx] ?? 120 };
      document.body.style.cursor = "col-resize";
      document.body.style.userSelect = "none";
      window.addEventListener("mousemove", onResizeMove);
      window.addEventListener("mouseup", onResizeEnd);
    },
    [widths, onResizeMove, onResizeEnd]
  );
  // double-clic sur la poignee : largeur ajustee au texte le plus long (en-tete et lignes affichees)
  const onResizeAutofit = useCallback(
    (e: React.MouseEvent, idx: number) => {
      e.preventDefault();
      e.stopPropagation();
      if (!view) return;
      const col = view.columns[idx];
      const th = e.currentTarget.parentElement as HTMLElement;
      const td = scrollRef.current?.querySelector("tbody td") as HTMLElement | null;
      const ctx = document.createElement("canvas").getContext("2d");
      if (!ctx) return;
      ctx.font = getComputedStyle(th).font;
      // en-tete + flèche de tri
      let w = ctx.measureText(colLabel(col) + " ▾").width;
      ctx.font = getComputedStyle(td ?? th).font;
      // shortcut: 5000 premieres lignes mesurees, suffisant pour l'ajustement visuel
      for (const r of displayed.slice(0, 5000)) {
        const t = fmtColCell(col, r.values[col], tz);
        if (t) w = Math.max(w, ctx.measureText(t.length > 400 ? t.slice(0, 400) : t).width);
      }
      const width = Math.min(Math.max(Math.ceil(w) + 28, 50), 1400);
      setColW((prev) => {
        const base = prev.length ? prev.slice() : baseWidths.slice();
        base[idx] = width;
        return base;
      });
    },
    [view, displayed, tz, baseWidths]
  );

  const rowVirt = useVirtualizer({
    count: displayed.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => 24,
    overscan: 20,
  });
  const vItems = rowVirt.getVirtualItems();
  const padTop = vItems.length ? vItems[0].start : 0;
  const padBottom = vItems.length
    ? rowVirt.getTotalSize() - vItems[vItems.length - 1].end
    : 0;

  // revenir en haut quand le filtre / la vue / le tri change (sinon la plage
  // virtualisee peut rester au-dela des lignes filtrees et n'afficher rien)
  useEffect(() => {
    if (scrollRef.current) scrollRef.current.scrollTop = 0;
    rowVirt.scrollToOffset(0);
  }, [filter, sel, sortCol, sortAsc, dateFrom, dateTo, colFilters, rowVirt]);

  const toggleSort = (c: string) => {
    if (dragDoneRef.current) return;
    if (sortCol === c) setSortAsc((v) => !v);
    else {
      setSortCol(c);
      setSortAsc(true);
    }
  };

  const exportTable = async (format: "csv" | "xlsx") => {
    if (!view || !sel) return;
    if (sel.kind === "tags" || sel.kind === "keywords" || sel.kind === "kwresults") {
      await message(
        "Export direct non disponible pour cette vue. Utilisez le rapport HTML (éléments marqués) ou une autre vue.",
        { title: "NavForensics" }
      );
      return;
    }
    try {
      const path = await save({
        filters: [{ name: format.toUpperCase(), extensions: [format] }],
      });
      if (!path) return;
      if (sel.kind === "cat") {
        await api.exportCategory(sel.ai, sel.ci, path, tz, format);
      } else {
        const term =
          sel.kind === "search"
            ? sel.term
            : sel.kind === "flagged"
            ? sel.browser
            : sel.kind === "merged"
            ? sel.key
            : sel.kind === "social"
            ? sel.app
            : null;
        await api.exportView(sel.kind, term, noisy, path, tz, format);
      }
      const h = await api.sha256Of(path).catch(() => "");
      await message(`Export terminé : ${path}${h ? "\n\nSHA-256 : " + h : ""}`, {
        title: "NavForensics",
      });
    } catch (e) {
      await reportError(e);
    }
  };
  const exportTimesketch = async () => {
    try {
      const path = await save({ defaultPath: "navforensics-timesketch.csv", filters: [{ name: "CSV", extensions: ["csv"] }] });
      if (!path) return;
      const n = await withProgress("Chronologie Timesketch…", () => api.exportTimesketch(path));
      const h = await api.sha256Of(path).catch(() => "");
      await message(`${n} évènement(s) exporté(s) : ${path}\n\nÀ importer dans Timesketch (ou psort / Plaso).${h ? "\n\nSHA-256 : " + h : ""}`, { title: "NavForensics" });
    } catch (e) {
      await reportError(e);
    }
  };
  const exportSqlite = async () => {
    try {
      const path = await save({
        defaultPath: "navforensics-export.sqlite",
        filters: [{ name: "SQLite", extensions: ["sqlite", "db"] }],
      });
      if (!path) return;
      const st = await withProgress("Base SQLite…", () => api.exportSqlite(path, tz, noisy, reportOpts));
      setShowReportOpts(false);
      const h = await api.sha256Of(path).catch(() => "");
      await message(
        `Base SQLite générée : ${path}\n\n${st.artefacts} artefact(s), ${st.categories} catégorie(s), ` +
          `${st.lignes} ligne(s), ${st.bibliotheque} requête(s) dans la bibliothèque. ` +
          `Résultats cochés : tables « res_… ».` +
          (h ? `\n\nSHA-256 : ${h}` : ""),
        { title: "NavForensics" }
      );
    } catch (e) {
      await message(String(e), { title: "Export SQLite impossible" });
    }
  };

  const allChecked =
    REPORT_SECTIONS.every(([k]) => k === ONLINE_SECTION || reportOpts[k]) && viewChoices.every(([k]) => reportOpts.include_views.includes(k));
  const noneChecked =
    REPORT_SECTIONS.every(([k]) => !reportOpts[k]) && reportOpts.include_views.length === 0;
  const setAllExport = (on: boolean) =>
    setReportOpts((o) => {
      const n: ReportOptions = { ...o, include_views: on ? viewChoices.map(([k]) => k) : [] };
      for (const [k] of REPORT_SECTIONS) if (!on || k !== ONLINE_SECTION) n[k] = on;
      return n;
    });
  const exportResultsXlsx = async () => {
    try {
      const path = await save({
        defaultPath: "navforensics-resultats.xlsx",
        filters: [{ name: "XLSX", extensions: ["xlsx"] }],
      });
      if (!path) return;
      const n = await withProgress("Classeur XLSX…", () => api.exportResultsXlsx(path, tz, reportOpts));
      setShowReportOpts(false);
      const h = await api.sha256Of(path).catch(() => "");
      await message(`Classeur généré : ${path}\n\n${n} feuille(s), une par résultat non vide.${h ? "\n\nSHA-256 : " + h : ""}`, {
        title: "NavForensics",
      });
    } catch (e) {
      await reportError(e);
    }
  };

  const exportReport = async (format: "html" | "pdf" = "html") => {
    try {
      const ext = format === "pdf" ? "pdf" : "html";
      const path = await save({
        filters: [{ name: format.toUpperCase(), extensions: [ext] }],
      });
      if (!path) return;
      if (format === "pdf") {
        await api.exportReportPdf(path, tz, noisy, caseInfo, reportOpts, identityPick);
      } else {
        await api.exportReport(path, tz, noisy, caseInfo, reportOpts, identityPick);
      }
      setShowReportOpts(false);
      const h = await api.sha256Of(path).catch(() => "");
      await message(`Rapport généré : ${path}${h ? "\n\nSHA-256 : " + h : ""}`, {
        title: "NavForensics",
      });
    } catch (e) {
      await reportError(e);
    }
  };

  // --- multi-sélection, menu contextuel, multi-tag ---
  const rowUrl = (r: Row): string => {
    const cell = r.values["URL"];
    return cell && cell.t === "text" ? cell.v : "";
  };
  const copyUrls = async (rows: Row[]) => {
    const urls = rows.map(rowUrl).filter(Boolean);
    try {
      await navigator.clipboard.writeText(urls.join("\n"));
    } catch {
      /* clipboard indisponible */
    }
    setCtxMenu(null);
  };
  // Copie des lignes (en-têtes + valeurs séparées par des tabulations).
  const copyRows = async (rows: Row[]) => {
    if (!view) return;
    const cols = view.columns;
    const lines = [cols.join("\t"), ...rows.map((r) => cols.map((c) => fmtColCell(c, r.values[c], tz).replace(/[\t\r\n]+/g, " ")).join("\t"))];
    try {
      await navigator.clipboard.writeText(lines.join("\r\n"));
    } catch {
      /* clipboard indisponible */
    }
    setCtxMenu(null);
  };
  // source (navigateur, chemin, date de modif, taille) d'une ligne à marquer
  const sourceForRow = (
    r: Row
  ): { browser: string; path: string; modified: number | null; size: number | null } => {
    if (sel?.kind === "cat") {
      const o = over[sel.ai];
      if (o) return { browser: o.browser, path: o.path, modified: o.modified, size: o.size };
    }
    // Vues agrégées : la ligne porte le chemin du fichier source (colonne cachée).
    const chemin = cellText(r.values["_chemin"]);
    if (chemin) {
      const o = over.find((x) => x.path === chemin);
      return {
        browser: cellText(r.values["Navigateur"]) || (o ? o.browser : ""),
        path: chemin,
        modified: o ? o.modified : null,
        size: o ? o.size : null,
      };
    }
    const browser = cellText(r.values["Navigateur"]);
    const srcLabel = cellText(r.values["Source"]) || cellText(r.values["Scelle"]);
    const o =
      over.find((x) => x.evidence === srcLabel) ||
      (srcLabel ? over.find((x) => srcLabel.includes(x.evidence)) : undefined);
    if (o) return { browser: browser || o.browser, path: o.path, modified: o.modified, size: o.size };
    return { browser, path: "", modified: null, size: null };
  };
  // Rend une valeur de cellule : lien cliquable (ouverture navigateur) si URL.
  // Surligne chaque occurrence du mot-clé (même comparaison insensible à la casse que la recherche).
  const markKw = (val: string, kw?: string) => {
    if (!kw || !kw.trim()) return val;
    const parts = val.split(new RegExp(`(${kw.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")})`, "gi"));
    return parts.length < 2 ? val : parts.map((p, i) => (i % 2 ? <mark key={i} className="kwhit">{p}</mark> : p));
  };
  const cellContent = (val: string, kw?: string) => {
    if (/^https?:\/\//i.test(val.trim())) {
      return (
        <a
          className="celllink"
          href={val}
          title={"Ouvrir dans le navigateur : " + val}
          onClick={(e) => {
            e.preventDefault();
            e.stopPropagation();
            api.openUrl(val.trim()).catch(() => {});
          }}
        >
          {markKw(val, kw)}
        </a>
      );
    }
    return markKw(val, kw);
  };
  const applyTagToRows = async (rows: Row[]) => {
    if (!view || rows.length === 0) return;
    try {
      const now = new Date().toISOString();
      const entries: TagEntry[] = rows.map((r) => {
        const src = sourceForRow(r);
        const sig = sigOf(r, view.columns);
        const prev = tagBySig.get(sig);
        return {
          sig,
          label: tagLabel,
          color: tagColor,
          note: tagNote,
          context: view.title,
          summary: rowSummary(r, view.columns, tz),
          when: now,
          browser: src.browser,
          path: src.path,
          modified: src.modified,
          size: src.size,
          origin: (prev && tagOrigin(prev)) || viewOrigin(sel?.kind),
        };
      });
      await api.setTags(entries);
      await refreshTags();
      setTagModalRows(null);
      setDetail(null);
    } catch (e) {
      await reportError(e);
    }
  };
  const untagRows = async (sigs: string[]) => {
    try {
      await api.removeTags(sigs);
      await refreshTags();
      setCtxMenu(null);
    } catch (e) {
      await reportError(e);
    }
  };
  // Résultat de recherche : catégorie et ligne d'origine, si les sources n'ont pas changé depuis.
  const originOf = (r: Row) => {
    const [ai, ci, ri] = ["_ai", "_ci", "_ri"].map((k) => {
      const c = r.values[k];
      return c?.t === "int" ? c.v : -1;
    });
    const o = over[ai];
    return o && o.path === cellText(r.values["_chemin"]) && o.categories[ci] ? { ai, ci, ri } : null;
  };
  // Ouvre la catégorie d'origine : volet de gauche déplié dessus, ligne sélectionnée.
  const goToOrigin = ({ ai, ci, ri }: { ai: number; ci: number; ri: number }) => {
    const g = groups.find((x) => x.browser === over[ai].browser);
    const s = g?.subs.find((x) => x.items.some((it) => it.ai === ai && it.ci === ci));
    if (g && s) {
      const userKey = g.browser + "\u0000user\u0000" + s.user;
      const closed = [userKey, (s.user ? userKey : g.browser) + "\u0000" + s.name];
      const openKey = "open:" + g.browser;
      setCollapsedArr((prev) => [...prev.filter((k) => k !== openKey && !closed.includes(k)), openKey]);
    }
    clearFilters(); // un filtre actif masquerait la ligne
    gotoIdx.current = ri;
    setSel({ kind: "cat", ai, ci });
    setCtxMenu(null);
  };
  // Dernière visite du site, demandée à l'ouverture du détail.
  const [detailVisit, setDetailVisit] = useState<[number, boolean] | null>(null);
  useEffect(() => {
    setDetailVisit(null);
    if (!detail || !view) return;
    let stale = false;
    const o = sel?.kind === "cat" ? { ai: sel.ai, ci: sel.ci, ri: view.rows.indexOf(detail) } : originOf(detail);
    api
      .lastVisit(o && o.ri >= 0 ? [o.ai, o.ci, o.ri] : null, sourceForRow(detail).path, rowUrl(detail))
      .then((v) => !stale && setDetailVisit(v))
      .catch(reportError);
    return () => {
      stale = true;
    };
  }, [detail]); // eslint-disable-line react-hooks/exhaustive-deps
  // ouvre le menu contextuel ; si la ligne n'est pas dans la sélection, elle la remplace
  const openCtx = (e: React.MouseEvent, r: Row) => {
    e.preventDefault();
    if (!view) return;
    const sig = sigOf(r, view.columns);
    if (!selected.has(sig)) setSelected(new Set([sig]));
    setCtxMenu({ x: e.clientX, y: e.clientY, row: r });
  };
  const toggleSelect = (e: React.MouseEvent, r: Row, idx: number) => {
    if (!view) return;
    setCursor(idx);
    if (e.shiftKey && anchor !== null) {
      selectRange(anchor, idx);
      return;
    }
    setAnchor(idx);
    const sig = sigOf(r, view.columns);
    setSelected((prev) => {
      const next = e.ctrlKey || e.metaKey ? new Set(prev) : new Set<string>();
      if (next.has(sig)) next.delete(sig);
      else next.add(sig);
      return next;
    });
  };
  // lignes couramment sélectionnées (objets Row) dans la vue filtrée
  const selectedRows = (): Row[] => {
    if (!view) return [];
    return displayed.filter((r) => selected.has(sigOf(r, view.columns)));
  };

  // Convertit une ligne (vue courante) en map colonne→texte affiché,
  // pour l'envoyer au moteur comme élément d'identité retenu.
  const rowToStrMap = (r: Row): Record<string, string> => {
    const m: Record<string, string> = {};
    if (!view) return m;
    for (const c of view.columns) m[c] = fmtCell(r.values[c], tz);
    return m;
  };

  // Ajoute au rapport les éléments d'identité sélectionnés (sans doublon).
  const addIdentityToReport = (rows: Row[]) => {
    const maps = rows.map(rowToStrMap);
    setIdentityPick((prev) => {
      const seen = new Set(prev.map((m) => JSON.stringify(m)));
      const add = maps.filter((m) => !seen.has(JSON.stringify(m)));
      return [...prev, ...add];
    });
  };

  const runKeywordSearch = (items: KwItem[]) => {
    setKwQuery(items);
    setSel({ kind: "keywords" });
    setShowKw(false);
  };

  const runFxDecrypt = () => {
    setFxPwd(fxPromptVal);
    setShowFxPrompt(false);
    setSel({ kind: "fxpasswords" });
  };

  // --- marquage / annotation ---
  const refreshTags = async () => {
    try {
      setTags(await api.listTags());
      refreshResCounts();
    } catch (e) {
      await reportError(e);
    }
  };
  const applyTag = async () => {
    if (!detail || !view) return;
    try {
      const src = sourceForRow(detail);
      const sig = sigOf(detail, view.columns);
      const prev = tagBySig.get(sig);
      await api.setTag({
        sig,
        label: tagLabel,
        color: tagColor,
        note: tagNote,
        context: view.title,
        summary: rowSummary(detail, view.columns, tz),
        when: new Date().toISOString(),
        browser: src.browser,
        path: src.path,
        modified: src.modified,
        size: src.size,
        origin: (prev && tagOrigin(prev)) || viewOrigin(sel?.kind),
      });
      await refreshTags();
      setDetail(null);
    } catch (e) {
      await reportError(e);
    }
  };
  const clearTag = async () => {
    if (!detail || !view) return;
    try {
      await api.removeTag(sigOf(detail, view.columns));
      await refreshTags();
      setDetail(null);
    } catch (e) {
      await reportError(e);
    }
  };
  const saveTagsFile = async () => {
    try {
      const path = await save({
        filters: [{ name: "JSON", extensions: ["json"] }],
        defaultPath: "marquages_navforensics.json",
      });
      if (!path) return;
      await api.saveTags(path);
      await message("Marquages enregistrés : " + path, { title: "NavForensics" });
    } catch (e) {
      await reportError(e);
    }
  };
  const loadTagsFile = async () => {
    try {
      const picked = await open({
        multiple: false,
        filters: [{ name: "JSON", extensions: ["json"] }],
        title: "Charger des marquages",
      });
      if (!picked || Array.isArray(picked)) return;
      setTags(await api.loadTags(picked));
      await message("Marquages chargés.", { title: "NavForensics" });
    } catch (e) {
      await reportError(e);
    }
  };

  // --- Colonne Résultats : entrées regroupées par thème ---
  const selKey = JSON.stringify(sel);
  const go = (key: string, label: string, target: Selection, count?: number, tip?: string, extra?: Partial<NavNode>): NavNode => ({
    key,
    label,
    count,
    tip,
    on: JSON.stringify(target) === selKey,
    onClick: () => setSel(target),
    ...extra,
  });
  const merged = (k: string, label: string, tip: string, children?: NavNode[]) =>
    go("res:" + k, label, { kind: "merged", key: k, label: label.replace(/^\S+ /, "") }, resCounts["merged_" + k] ?? 0, tip, { children });
  const identityNode: NavNode = go("identity", "🪪 Éléments d'identité", { kind: "identity" }, resCounts.identity ?? 0, undefined, {
    children: [...IDENT_GROUPS, IDENT_OTHER]
      .map((g) => {
        const types = Object.keys(identCounts)
          .filter((t) => identGroupOf(t) === g.key)
          .sort((a, b) => identCounts[b] - identCounts[a]);
        const total = types.reduce((a, t) => a + identCounts[t], 0);
        return go("identity:" + g.key, `${g.icon} ${g.label}`, { kind: "identity", group: g.key }, total, undefined, {
          children: types.map((t) => go("identity:t:" + t, t, { kind: "identity", type: t }, identCounts[t])),
        });
      })
      .filter((n) => n.count),
  });
  const chrKeys = Object.keys(resCounts).filter((k) => k.startsWith("chr:"));
  const passwordsNode: NavNode = {
    key: "passwords",
    label: "🔐 Mots de passe",
    tip: "Identifiants enregistrés dans les navigateurs",
    count: (resCounts.fxpasswords ?? 0) + chrKeys.reduce((a, k) => a + (resCounts[k] ?? 0), 0),
    children: [
      go("pw:fx", "🦊 Firefox", { kind: "fxpasswords" }, resCounts.fxpasswords ?? 0, "Déchiffre les mots de passe enregistrés dans Firefox (key4.db + logins.json)", {
        // Compteur à 0 tant que le déchiffrement n'a pas été lancé : l'entrée doit rester visible.
        keep: true,
        onClick: () => {
          setFxPromptVal(fxPwd);
          setShowFxPrompt(true);
        },
      }),
      ...chrKeys.map((k) =>
        go("pw:" + k, "🌐 " + k.slice(4), { kind: "chrpasswords", browser: k.slice(4) }, resCounts[k] ?? 0, "Identifiants Chromium : mots de passe déchiffrés sur ce poste (compte Windows courant), sinon état du champ"),
      ),
      { key: "pw:ie", label: "IE / Edge Legacy : non pris en charge", disabled: true, tip: "Stockés dans le registre et le coffre Windows" },
    ],
  };
  const SOCIAL_APPS: [string, string][] = [
    ["whatsapp", "WhatsApp"], ["snapchat", "Snapchat"], ["discord", "Discord"], ["facebook", "Facebook / Messenger"],
    ["instagram", "Instagram"], ["telegram", "Telegram"], ["x", "X (Twitter)"], ["tiktok", "TikTok"], ["linkedin", "LinkedIn"], ["reddit", "Reddit"],
  ];
  const socialLabel = "👥 Réseaux sociaux / messageries";
  const cloudLabel = "☁️ Stockage cloud";
  const kwTagged = tags.filter((t) => KW_ORIGINS.includes(tagOrigin(t))).length;
  const navGroups: NavGroup[] = [
    {
      key: "overview",
      label: "Vue d'ensemble",
      nodes: [
        go("timeline", "⏱ Timeline unifiée", { kind: "timeline" }),
        go("domains", "🌐 Regroupement par domaine", { kind: "domains" }),
        go("topdomains", "🏆 Top des domaines", { kind: "topdomains" }, resCounts.topdomains ?? 0, "Domaines classés par nombre de visites, cumulées sur tous les navigateurs"),
        go("vssvanished", "🗑️ Disparu depuis un cliché VSS", { kind: "vssvanished" }, resCounts.vssvanished ?? 0, "Entrées présentes dans une base au moment d'un cliché instantané et absentes de la base actuelle : indice d'effacement, borné par la date du cliché"),
        go("sessions", "🕒 Sessions de navigation", { kind: "sessions" }, resCounts.sessions ?? 0, "Visites regroupées en plages d'activité continue (nouvelle session après 30 min sans visite), tous navigateurs"),
        go("search_terms", "🔎 Termes recherchés", { kind: "search_terms" }),
        merged("urls", "🧩 URL décodées", "Liens magnet / ed2k, vidéos YouTube (position de lecture) et Google Maps (itinéraires, lieux, recherches) lus dans les URL"),
        go("stats", "📊 Statistiques", { kind: "stats" }),
        go("histogram", "📈 Histogramme d'activité", { kind: "histogram" }),
        go("heatmap", "🔥 Pattern of life", { kind: "heatmap" }, resCounts.heatmap ?? 0, "Répartition de l'activité par jour et heure"),
      ],
    },
    {
      key: "activity",
      label: "Activité",
      nodes: [
        go("res:opentabs", "🗂️ Derniers onglets ouverts", { kind: "opentabs" }, resCounts.opentabs ?? 0, "Onglets des sessions enregistrées (Chromium, Firefox), du plus récent au plus ancien", {
          children: [go("opentabs_live", "🟢 Onglets encore ouverts", { kind: "opentabs_live" }, resCounts.opentabs_live ?? 0, "Onglets présents dans la dernière session de chaque profil (non fermés)")],
        }),
        merged("typed", "⌨️ URLs saisies au clavier", "Visites dont l'URL a été tapée dans la barre d'adresse (transition « Saisie URL »)", [
          merged("omnibox", "🔤 Saisies barre d'adresse", "Début de saisie et page choisie (Network Action Predictor, moz_inputhistory)"),
          merged("typedreg", "🗝️ URLs saisies (registre)", "Adresses tapées dans Internet Explorer / Edge Legacy (NTUSER.DAT TypedURLs, date de saisie TypedURLsTime)"),
        ]),
        merged("icloudtabs", "☁️ Onglets d'autres appareils (iCloud)", "Onglets ouverts sur les autres appareils du compte iCloud (Safari CloudTabs.db) et onglets fermés récemment"),
        merged("synced", "🔄 Visites synchronisées", "Visites reçues d'un autre appareil par la synchronisation du compte (Chromium visit_source, GUID de l'appareil) : pas faites sur ce poste"),
        merged("navpaths", "🧭 Chemins de navigation", "Suite des pages qui mène à chaque page finale (recherche → site → page), d'après la visite précédente de chaque visite"),
        merged("dips", "👆 Interactions par site (DIPS)", "Première et dernière interaction de l'utilisateur par site (Chromium DIPS) : non vidée avec l'historique"),
        merged("mediahist", "🎵 Médias lus (Media History)", "Vidéos et morceaux lus : titre, artiste, album, durée, position, temps regardé (Chromium Media History)"),
        merged("visitedlinks", "🔎 Liens visités (Visited Links)", "Adresses dont l'empreinte figure dans le fichier Visited Links de Chromium : visitées même si l'historique a été effacé (« Dans l'historique » = Non)"),
        merged("notifs", "🔔 Notifications", "Notifications affichées par Windows (wpndatabase.db), dont celles des sites relayées par les navigateurs, et notifications des sites conservées par Chromium (Platform Notifications)"),
        merged("dwell", "⏱️ Temps passé par page", "Temps de lecture, de frappe et de défilement par page (Firefox moz_places_metadata) : page réellement consultée ou seulement ouverte"),
        merged("gaps", "🕳️ Effacements détectés", "Identifiants manquants dans les tables de visites et de téléchargements, date du dernier « Effacer les données de navigation » (Chromium) et réglages d'effacement / navigation privée (Preferences, prefs.js)"),
        merged("engagement", "📈 Engagement par site", "Score d'engagement et lecture de médias par site (Preferences) : survit souvent à l'effacement de l'historique", [
          merged("permissions", "🔐 Autorisations par site", "Caméra, micro, notifications, géolocalisation… accordées ou refusées (permissions.sqlite)"),
          merged("hsts", "🛡️ Sites HTTPS mémorisés", "Sites HSTS mémorisés avec dernier accès (SiteSecurityServiceState) : survit à l'effacement"),
        ]),
        go("geolocation", "📍 Géolocalisations", { kind: "geolocation" }, resCounts.geolocation ?? 0, "Adresses saisies, recherches cartographiques et coordonnées GPS, sur carte"),
        go("medias", "🎞️ Médias consultés", { kind: "medias" }, resCounts.medias ?? 0, "Images et vidéos dont l'URL figure dans l'historique des navigateurs"),
        merged("cacheidx", "🗃️ Cache (index)", "Éléments du cache HTTP lus par l'index : URL, date, statut, type, serveur, fichier de contenu"),
        ...(media.length ? [go("media", "🖼 Galerie média", { kind: "media" }, media.length)] : []),
        ...(htmls.length ? [go("html", "📄 Pages HTML", { kind: "html" }, htmls.length)] : []),
      ],
    },
    {
      key: "identity",
      label: "Identité et comptes",
      nodes: [
        identityNode,
        passwordsNode,
        go("sync", "🔄 Comptes synchronisés", { kind: "sync" }, resCounts.sync ?? 0, "Comptes de synchronisation liés aux profils"),
        go("syncdevices", "💻 Appareils synchronisés", { kind: "syncdevices" }, resCounts.syncdevices ?? 0, "Appareils déclarés sur le compte de synchronisation Chromium (Sync Data)"),
        go("res:social", socialLabel, { kind: "online", types: ["Reseau social", "Messagerie"], label: socialLabel }, resCounts.social ?? 0, undefined, {
          children: SOCIAL_APPS.map(([app, name]) =>
            go("social_" + app, name, { kind: "social", app, label: name }, resCounts["social_" + app] ?? 0,
              "Compte connecté (cookies), identifiants, contacts, profils consultés, conversations, groupes / serveurs, invitations, fichiers reçus, pages visitées"),
          ),
        }),
        merged("idb", "💬 Applications web (IndexedDB)", "E-mails, numéros, URL et textes trouvés dans les bases IndexedDB des sites (WhatsApp Web, Telegram, Discord…)"),
        go("online", "🌐 Services en ligne", { kind: "online" }),
        go("ga", "🍪 Cookies Google Analytics", { kind: "ga" }),
      ],
    },
    {
      key: "files",
      label: "Fichiers et envois",
      nodes: [
        go("downloads", "⬇️ Téléchargements", { kind: "downloads" }, resCounts.downloads ?? 0),
        merged("chain", "🔗 Du navigateur au logiciel P2P", "Lien magnet / ed2k ou fichier .torrent vu dans un navigateur, puis retrouvé (même empreinte, même nom) dans un logiciel P2P"),
        merged("diffusion", "📡 Partage et diffusion (P2P)", "Fichiers proposés ou envoyés à d'autres : octets envoyés, demandes reçues, partage actif (known.met, reprise BitTorrent, bibliothèque Shareaza)"),
        merged("zone", "📥 Origine des téléchargements", "Flux NTFS Zone.Identifier : URL et page d'origine des fichiers téléchargés, même après effacement de l'historique"),
        go("uploads", "📤 Envois de fichiers (uploads)", { kind: "uploads" }, resCounts.uploads ?? 0,
          "Ce que l'utilisateur a pu envoyer sur Internet : dossier ouvert pour un envoi, pages d'envoi, liens de partage et espaces de fichiers personnels"),
        go("cloud", cloudLabel, { kind: "online", types: ["Stockage cloud"], label: cloudLabel }, resCounts.cloud ?? 0),
      ],
    },
    {
      key: "anon",
      label: "Anonymisation et risques",
      nodes: [
        go("darkweb", "🧅 Dark web (.onion)", { kind: "darkweb" }, resCounts.darkweb ?? 0, "Adresses .onion / .i2p trouvées, navigateur utilisé et dates"),
        go("vpn", "🛡️ VPN / anonymiseurs", { kind: "vpn" }, resCounts.vpn ?? 0),
        go("flagged", "🚩 Liens signalés (tous)", { kind: "flagged", browser: null }, undefined, undefined, { flag: true }),
        go("crypto", "₿ Crypto-actifs", { kind: "crypto" }, resCounts.crypto ?? 0, "Adresses crypto, plateformes et phrases mnémoniques possibles"),
        go("recovered", "♻️ Récupérés (supprimés)", { kind: "recovered" }, resCounts.recovered ?? 0, "Enregistrements supprimés récupérés par carving SQLite"),
      ],
    },
    {
      key: "tech",
      label: "Technique",
      nodes: [
        go("limits", "⚠️ Limites rencontrées", { kind: "limits" }, resCounts.limits ?? 0, "Erreurs de chargement, lectures incomplètes, recherches interrompues et profils non déchiffrés. Reprises dans les rapports."),
        go("extensions", "🧩 Extensions", { kind: "extensions" }, resCounts.extensions ?? 0, "Extensions installées et leurs permissions"),
        merged("ffcache", "🗃️ Cache Firefox (cache2)", "Éléments du cache disque Firefox : URL, dernière récupération, nombre de récupérations, statut HTTP, type, serveur"),
        merged("netstate", "🌐 Serveurs contactés", "Serveurs avec lesquels le navigateur a négocié HTTP/2 ou QUIC, et site d'origine (Chromium Network Persistent State)"),
        go("cast", "📺 Appareils Cast découverts", { kind: "cast" }, resCounts.cast ?? 0, "Appareils de diffusion découverts par l'extension Chrome Media Router (IP, modèle, réseau)"),
      ],
    },
    {
      key: "search",
      label: "Recherches et marquages",
      nodes: [
        { key: "keywords", label: "🔑 Recherche par mots-clés…", on: sel?.kind === "keywords", onClick: () => setShowKw(true) },
        go("kwresults", "🔑 Recherches / mots-clés", { kind: "kwresults" }, kwTagged,
          `Éléments marqués issus des recherches (${kwFound + Object.values(searchFound).reduce((a, b) => a + b, 0)} trouvés)`),
        go("ioc", "🎯 Correspondances IOC", { kind: "ioc" }, resCounts.ioc ?? 0, "Correspondances de la liste de surveillance (IOC) chargée"),
        go("tags", "🏷 Éléments marqués", { kind: "tags" }, tags.length, undefined, { flag: true }),
      ],
    },
  ];

  // Bloc d'un navigateur ou d'un logiciel P2P : sous-onglets (repliables) puis éléments.
  const renderGroup = (g: BrowserGroup) => {
            const badge = browserBadge(g.browser);
            // Blocs navigateurs fermés par défaut : la clé « open: » marque ceux dépliés.
            const open = collapsed.has("open:" + g.browser);
            const inst = g.installed != null ? fmtCell({ t: "time", v: g.installed }, tz) : null;
            const meta = (g.p2p || g.comm) && (g.version || inst)
              ? [g.version ? "version " + g.version : "", inst ? "installé le " + inst : ""].filter(Boolean).join(" · ")
              : "";
            return (
            <div key={g.browser}>
              <div
                className="node browser"
                onClick={() => toggleCollapsed("open:" + g.browser)}
                title={meta || undefined}
              >
                <span className="chev">{open ? "▾" : "▸"}</span>
                <span className="browbadge" style={{ background: badge.bg }}>{badge.ch}</span>
                {g.browser}
                {meta && <div className="count" style={{ marginLeft: 22, fontSize: 11 }}>{meta}</div>}
              </div>
              {open && (() => {
                // Plusieurs comptes Windows : niveau « utilisateur » entre navigateur et catégories.
                const users = [...new Set(g.subs.flatMap((s) => (s.user ? [s.user] : [])))];
                const own = g.subs.filter((s) => !s.user);
                return [
                  ...users.map((u) => {
                    const userKey = g.browser + "\u0000user\u0000" + u;
                    const userOpen = !collapsed.has(userKey);
                    const subs = g.subs.filter((s) => s.user === u);
                    const n = subs.reduce((t, s) => t + s.items.reduce((c, it) => c + it.count, 0), 0);
                    return (
                      <div key={"u:" + u}>
                        <div className="node subhdr" onClick={() => toggleCollapsed(userKey)} title={`Compte Windows « ${u} »`}>
                          <span className="chev">{userOpen ? "▾" : "▸"}</span>
                          👤 {u} <span className="count">({n})</span>
                        </div>
                        {userOpen && <div style={{ paddingLeft: 12 }}>{subs.map((s, si) => renderSub(s, si, userKey))}</div>}
                      </div>
                    );
                  }),
                  ...own.map((s, si) => renderSub(s, si, g.browser)),
                ];
              })()}
            </div>
          );
  };

  const renderSub = (s: SubGroup, si: number, parent: string) => {
                const subKey = parent + "\u0000" + s.name;
                const subOpen = !collapsed.has(subKey);
                return (
                <div key={s.name + si}>
                  <div
                    className="node subhdr"
                    onClick={() => toggleCollapsed(subKey)}
                  >
                    <span className="chev">{subOpen ? "▾" : "▸"}</span>
                    {s.name}
                  </div>
                  {subOpen && s.items.map((it, ii) => {
                    const on =
                      it.kind === "cat"
                        ? sel?.kind === "cat" && sel.ai === it.ai && sel.ci === it.ci
                        : sel?.kind === "flagged" && sel.browser === it.browser;
                    return (
                      <div
                        key={ii}
                        className={
                          "node child" +
                          (it.kind === "flagged" ? " flag" : "") +
                          (on ? " sel" : "")
                        }
                        onClick={() => openItem(it)}
                      >
                        {it.label}{" "}
                        {it.kind === "cat" && (
                          <span className="count">({it.count})</span>
                        )}
                      </div>
                    );
                  })}
                </div>
                );
  };

  // --- Sélection de lignes : plage Maj+clic / Maj+flèches ---
  const selectRange = (a: number, b: number) => {
    if (!view) return;
    const [lo, hi] = a < b ? [a, b] : [b, a];
    setSelected(new Set(displayed.slice(lo, hi + 1).map((r) => sigOf(r, view.columns))));
  };
  useEffect(() => {
    setCursor(null);
    setAnchor(null);
    const i = gotoRow.current ? displayed.indexOf(gotoRow.current) : -1;
    if (i < 0 || !view) return;
    const row = displayed[i];
    gotoRow.current = null;
    setSelected(new Set([sigOf(row, view.columns)]));
    setCursor(i);
    setAnchor(i);
    // Image suivante : le tableau doit d'abord avoir la hauteur de la nouvelle vue.
    requestAnimationFrame(() => {
      rowVirt.scrollToIndex(i, { align: "center" });
      navRef.current?.querySelector(".node.sel")?.scrollIntoView({ block: "nearest" });
    });
  }, [displayed]); // eslint-disable-line react-hooks/exhaustive-deps

  // --- Filtres actifs (bandeau au-dessus du tableau) ---
  const frDate = (d: string) => d.split("-").reverse().join("/");
  const colFilterCount = Object.values(colFilters).filter((v) => v.trim()).length;
  const activeFilters: string[] = [];
  if (filter.trim()) activeFilters.push(`texte « ${filter.trim()} »`);
  if (dateFrom || dateTo)
    activeFilters.push(
      `dates${dateFrom ? " du " + frDate(dateFrom) : ""}${dateTo ? " au " + frDate(dateTo) : ""} (${tz === "UTC" ? "UTC" : "heure locale"})`,
    );
  if (colFilterCount) activeFilters.push(`${colFilterCount} filtre${colFilterCount > 1 ? "s" : ""} de colonne`);
  if (timeSel) activeFilters.push("période choisie sur la frise");
  const clearFilters = () => {
    setFilter("");
    setDateFrom("");
    setDateTo("");
    setColFilters({});
    setTimeSel(null);
  };

  // --- Titre de la fenêtre : version, cas et image(s) chargée(s) ---
  useEffect(() => {
    const base = (p: string) => p.split(/[\\/]/).pop() || p;
    const imgs = sources.filter((x) => x.kind === "e01").flatMap((x) => x.paths);
    const names = (imgs.length ? imgs : sources.flatMap((x) => x.paths)).map(base);
    let t = `NavForensics ${appVersion}`.trim();
    if (caseFile) t += ` — ${base(caseFile)}`;
    if (names.length) t += ` — ${names.slice(0, 3).join(", ")}${names.length > 3 ? ` (+${names.length - 3})` : ""}`;
    getCurrentWindow().setTitle(t).catch(() => {});
  }, [sources, caseFile, appVersion]);

  // --- Glisser-déposer : images, cas, dossiers ou bases ---
  const [dragOver, setDragOver] = useState(false);
  const onDrop = async (paths: string[]) => {
    if (busy.current || modalOpen() || paths.length === 0) return;
    const ext = (p: string) => (p.split(".").pop() ?? "").toLowerCase();
    const nfcase = paths.find((p) => ext(p) === "nfcase");
    if (nfcase) return openCasePath(nfcase);
    const imgExt = IMAGE_EXTS.map((x) => x.toLowerCase());
    const images = paths.filter((p) => imgExt.includes(ext(p)));
    const rest = paths.filter((p) => !images.includes(p));
    const isDir = await Promise.all(rest.map((p) => api.pathIsDir(p).catch(() => false)));
    if (images.length) await loadImagePaths(images);
    for (const d of rest.filter((_, i) => isDir[i])) await loadFolderPath(d);
    const files = rest.filter((_, i) => !isDir[i]);
    if (files.length) await loadFilePaths(files);
  };
  const dropRef = useRef(onDrop);
  dropRef.current = onDrop;
  useEffect(() => {
    let un: (() => void) | undefined;
    getCurrentWebview()
      .onDragDropEvent((e) => {
        const t = e.payload.type;
        setDragOver(t === "enter" || t === "over");
        if (t === "drop") dropRef.current(e.payload.paths);
      })
      .then((f) => (un = f))
      .catch(() => {});
    return () => un?.();
  }, []);

  // --- Raccourcis clavier ---
  const onKey = (e: KeyboardEvent) => {
    if (modalOpen() || progress) return;
    const t = e.target as HTMLElement;
    const typing = !!t.closest?.("input, textarea, select");
    const ctrl = e.ctrlKey || e.metaKey;
    const k = e.key.toLowerCase();
    if (e.key === "Escape") {
      if (ctxMenu) setCtxMenu(null);
      else if (menu) setMenu(null);
      else if (typing) t.blur();
      else if (selected.size) setSelected(new Set());
      return;
    }
    if (ctrl && k === "f") {
      e.preventDefault();
      filterRef.current?.focus();
      filterRef.current?.select();
      return;
    }
    if (ctrl && k === "s") {
      e.preventDefault();
      saveCaseFile();
      return;
    }
    if (ctrl && k === "o") {
      e.preventDefault();
      openCaseFile();
      return;
    }
    if (typing || !view || t.closest?.(".nav")) return;
    const n = displayed.length;
    if (!n) return;
    const page = Math.max(1, Math.floor((scrollRef.current?.clientHeight ?? 480) / 24) - 2);
    const moves: Record<string, number> = { ArrowDown: 1, ArrowUp: -1, PageDown: page, PageUp: -page, Home: -n, End: n };
    if (e.key in moves) {
      e.preventDefault();
      const next = Math.min(n - 1, Math.max(0, (cursor ?? -1) + moves[e.key]));
      if (e.shiftKey) selectRange(anchor ?? cursor ?? next, next);
      else {
        setSelected(new Set([sigOf(displayed[next], view.columns)]));
        setAnchor(next);
      }
      if (e.shiftKey && anchor === null) setAnchor(cursor ?? next);
      setCursor(next);
      rowVirt.scrollToIndex(next, { align: "auto" });
    } else if (e.key === "Enter" && cursor !== null) {
      e.preventDefault();
      setDetail(displayed[cursor]);
    } else if (k === "m" && !ctrl) {
      const rows = selected.size ? selectedRows() : cursor !== null ? [displayed[cursor]] : [];
      if (rows.length) setTagModalRows(rows);
    } else if (ctrl && k === "a") {
      e.preventDefault();
      selectRange(0, n - 1);
    } else if (ctrl && k === "c" && selected.size && !window.getSelection()?.toString()) {
      e.preventDefault();
      copyRows(selectedRows());
    }
  };
  const keyRef = useRef(onKey);
  keyRef.current = onKey;
  useEffect(() => {
    const h = (e: KeyboardEvent) => keyRef.current(e);
    window.addEventListener("keydown", h);
    return () => window.removeEventListener("keydown", h);
  }, []);

  // --- Détail : ligne précédente / suivante (boutons et flèches ← →) ---
  const detailIdx = detail ? displayed.indexOf(detail) : -1;
  const stepDetail = (d: number) => {
    const i = detailIdx + d;
    if (detailIdx < 0 || i < 0 || i >= displayed.length) return;
    setDetail(displayed[i]);
    setCursor(i);
    rowVirt.scrollToIndex(i, { align: "auto" });
  };
  const stepRef = useRef(stepDetail);
  stepRef.current = stepDetail;
  useEffect(() => {
    if (!detail) return;
    const h = (e: KeyboardEvent) => {
      if ((e.target as HTMLElement).closest?.("input, textarea, select")) return;
      if (e.key === "ArrowLeft") stepRef.current(-1);
      else if (e.key === "ArrowRight") stepRef.current(1);
    };
    window.addEventListener("keydown", h);
    return () => window.removeEventListener("keydown", h);
  }, [detail !== null]); // eslint-disable-line react-hooks/exhaustive-deps
  const copyText = (txt: string) => navigator.clipboard.writeText(txt).catch(() => {});

  // --- Largeur de la colonne gauche mémorisée (fin du redimensionnement) ---
  useEffect(() => {
    const up = () => {
      const w = navRef.current?.offsetWidth;
      if (w && Math.abs(w - navWidth) > 2) setNavWidth(w);
    };
    window.addEventListener("mouseup", up);
    return () => window.removeEventListener("mouseup", up);
  }, [navWidth, setNavWidth]);

  // --- Galeries : affichage progressif (200 vignettes de plus au défilement) ---
  const [shown, setShown] = useState(200);
  useEffect(() => setShown(200), [sel]);

  const showWelcome = over.length === 0 && !sel;

  return (
    <div className="app">
      <div className="toolbar">
        {(
          [
            ["fichier", "📂 Fichier", [
              ["➕ Fichiers…", addFiles, "Bases de navigateurs sélectionnées une à une"],
              ["📁 Dossier…", addFolder, "Scanner un dossier (profils détectés automatiquement)"],
              ["💽 Image(s)…", loadE01, "Extraire les artefacts des navigateurs d'une ou plusieurs images : E01, brutes, VHD / VHDX, AD1 (NTFS, ext4, FAT/exFAT)"],
              ["🧩 Cache…", addCache, "Carving d'un dossier de cache"],
              ["🖼 Cache média/HTML…", loadMedia, "Images, vidéos et pages HTML en cache"],
              ["🔎 Auto-détection (ce poste)", autodetectRun, "Détecter et charger les profils des navigateurs de cette machine"],
              "sep",
              ["＋ Ajouter une source (scellé)…", () => setSrcForm({ scelle: "", kind: "e01", paths: [], deep: false, added_ms: 0 }), "Source nommée, plusieurs images possibles, analyse approfondie (Tor dissimulé, liens .onion)"],
              "sep",
              ["📂 Ouvrir un cas…", openCaseFile, "Recharger un fichier .nfcase (sources, marquages, contrôle des empreintes)"],
              ["💾 Enregistrer le cas…", saveCaseFile, "Enregistrer sources, informations du dossier et marquages (.nfcase)"],
              "sep",
              ["🗑 Vider", clearAll],
              "sep",
              ["⏻ Quitter", () => api.quit()],
            ]],
            ["analyse", "🔍 Analyse", [
              ["🔑 Mots-clés…", () => setShowKw(true)],
              ["🎯 Liste IOC…", loadIoc, "Charger une liste de surveillance (IOC) et rechercher les correspondances"],
              ["🗂 Sources (navigateur par scellé)…", () => setShowSources(true), "Forcer/corriger le navigateur d'un scellé"],
            ]],
            ["cas", "🗃 Cas", [
              ["📋 Informations du dossier…", () => setShowCase(true)],
              "sep",
              ["💾 Enregistrer les marquages…", saveTagsFile, "Enregistrer les marquages (JSON)"],
              ["📂 Charger des marquages…", loadTagsFile, "Charger des marquages (JSON)"],
            ]],
            ["affichage", "👁 Affichage", [
              ...THEMES.map((t): MenuItem => [`${theme === t ? "✓" : "\u2003"} Thème ${t}`, () => setTheme(t)]),
              "sep",
              [`${noisy ? "✓" : "\u2003"} Inclure cookies et autofill (timeline, domaines)`, () => setNoisy(!noisy), "Ajoute les cookies et les saisies de formulaire à la timeline unifiée et au regroupement par domaine"],
              [`${showEmpty ? "✓" : "\u2003"} Afficher les résultats vides`, () => setShowEmpty(!showEmpty)],
              "sep",
              ["⌨ Raccourcis clavier…", () => setShowHelp(true), "Liste dans l'aide, section « Clavier »"],
            ]],
            ["export", "⬇ Export", [
              ["⬇ CSV (vue courante)", () => exportTable("csv")],
              ["⬇ XLSX (vue courante)", () => exportTable("xlsx")],
              ["🕒 Chronologie pour Timesketch / Plaso (CSV)", exportTimesketch, "Tous les évènements datés, en UTC (message, datetime, timestamp, timestamp_desc)"],
              "sep",
              ["📄 Rapport HTML / PDF, classeur XLSX, base SQLite (choix des résultats)…", () => setShowReportOpts(true), "Cocher les résultats à inclure (tout cocher / tout décocher), puis choisir le format"],
            ]],
          ] as [string, string, MenuItem[]][]
        ).map(([id, label, items]) => (
          <div className="dropdown" key={id} onMouseLeave={() => setMenu(null)}>
            <button className={"btn" + (menu === id ? " on" : "")} onClick={() => setMenu(menu === id ? null : id)}>
              {label} ▾
            </button>
            {menu === id && (
              <div className="dropmenu">
                {items.map((it, i) =>
                  it === "sep" ? (
                    <div className="dropsep" key={i} />
                  ) : (
                    <div
                      className="dropitem"
                      key={i}
                      title={it[2]}
                      onClick={() => {
                        setMenu(null);
                        it[1]();
                      }}
                    >
                      {it[0]}
                    </div>
                  ),
                )}
              </div>
            )}
          </div>
        ))}
        <div className="sep" />
        <span className="lbl">Fuseau :</span>
        <select value={tz} onChange={(e) => setTz(e.target.value)} title="Fuseau d'affichage des dates (et du filtre de dates)">
          <option value="UTC">UTC</option>
          <option value="Local">Heure locale</option>
        </select>
        <div className="grow" />
        <span className="lbl">Recherche globale :</span>
        <input
          value={gsearch}
          onChange={(e) => setGsearch(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && runSearch()}
          placeholder="mot-clé…"
          style={{ width: 200 }}
        />
        <button className="btn" onClick={runSearch}>🔎</button>
        <button className="btn" onClick={() => setShowHelp(true)} title="Aide / emplacements des profils">❓ Aide</button>
      </div>

      <div className="body">
        <div className="nav" ref={navRef} style={{ width: navWidth }}>
          <div className="navsearch" hidden={groups.length === 0}>
            <input
              value={navQuery}
              onChange={(e) => setNavQuery(e.target.value)}
              placeholder="chercher une vue…"
              aria-label="Chercher une vue"
            />
            <label className="lbl" title="Afficher aussi les entrées sans élément">
              <input type="checkbox" checked={showEmpty} onChange={(e) => setShowEmpty(e.target.checked)} /> vides
            </label>
          </div>
          {groups.length > 0 && (
            <NavTree groups={navGroups} collapsed={collapsed} toggle={toggleCollapsed} query={navQuery} showEmpty={showEmpty} />
          )}
          {groups.some((g) => !g.p2p && !g.comm && !g.system) && <div className="navhdr navsub">Navigateurs</div>}
          {groups.filter((g) => !g.p2p && !g.comm && !g.system).map((g) => renderGroup(g))}
          {groups.some((g) => g.p2p) && (
            <>
              <div className="navhdr navsub" title="Logiciels de partage pair-à-pair détectés : eMule, Shareaza, clients BitTorrent…">P2P</div>
              <div
                className={"node child" + (sel?.kind === "p2p" ? " sel" : "")}
                onClick={() => setSel({ kind: "p2p" })}
                title="Tous les éléments P2P sur une seule vue exportable (logiciel, version, installation, artefact, élément, date)"
              >🔗 Synthèse P2P <span className="count">({resCounts.p2p ?? 0})</span></div>
              {groups.filter((g) => g.p2p).map((g) => renderGroup(g))}
            </>
          )}
          {groups.some((g) => g.comm) && (
            <>
              <div className="navhdr navsub" title="Messageries et logiciels de communication détectés : Session…">Communications</div>
              <div
                className={"node child" + (sel?.kind === "comms" ? " sel" : "")}
                onClick={() => setSel({ kind: "comms" })}
                title="Une ligne par compte : logiciel, version, installation, première et dernière activité, conversations, messages"
              >💬 Synthèse communications <span className="count">({resCounts.comms ?? 0})</span></div>
              {groups.filter((g) => g.comm).map((g) => renderGroup(g))}
            </>
          )}
          {groups.some((g) => g.system) && (
            <>
              <div className="navhdr navsub" title="Traces système de l'utilisateur, hors navigateurs : Windows Timeline…">Activité Windows</div>
              {groups.filter((g) => g.system).map((g) => renderGroup(g))}
            </>
          )}
          {groups.length === 0 && (
            <div className="navhdr">Aucune source chargée : menu Fichier, ou glissez-déposez une image, un dossier ou un cas.</div>
          )}
        </div>

        <div className={"right" + (dragOver ? " dragover" : "")}>
          {showWelcome && (
            <Welcome
              version={appVersion}
              onImage={loadE01}
              onFolder={addFolder}
              onCase={openCaseFile}
              onLocal={autodetectRun}
              recent={recent}
              onRecent={openCasePath}
              onForget={(p) => setRecent((l) => l.filter((x) => x !== p))}
            />
          )}
          <div className="filterbar" hidden={showWelcome}>
            <span className="lbl">Filtre :</span>
            <input ref={filterRef} value={filter} onChange={(e) => setFilter(e.target.value)} placeholder="filtrer la vue… (Ctrl+F)" />
            <button className="btn" onClick={() => setFilter("")}>✖</button>
            <span className="sep" />
            <span className="lbl">Du :</span>
            <input type="date" value={dateFrom} onChange={(e) => setDateFrom(e.target.value)} />
            <span className="lbl">au :</span>
            <input type="date" value={dateTo} onChange={(e) => setDateTo(e.target.value)} />
            <button
              className="btn"
              title="Effacer la plage de dates"
              onClick={() => {
                setDateFrom("");
                setDateTo("");
              }}
            >✖ dates</button>
            <span className="entries">
              {view ? `${displayed.length} / ${view.rows.length} entrées` : ""}
            </span>
          </div>

          {view && activeFilters.length > 0 && !showWelcome && (
            <div className="activefilters" role="status">
              <span>⚠ Filtres actifs : {activeFilters.join(" · ")}</span>
              <button className="btn small" onClick={clearFilters}>Tout effacer</button>
            </div>
          )}
          {view?.note && !showWelcome && (
            <div className="activefilters" role="status">
              <span>⚠ {view.note}</span>
            </div>
          )}
          <div className="tablewrap" ref={scrollRef} hidden={showWelcome}>
            {sel?.kind === "geolocation" && geoPoints.length > 0 && (
              <GeoMap points={geoPoints} online={mapOnline} onOnline={() => setMapOnline(true)} onOpen={(u) => api.openUrl(u).catch(() => {})} />
            )}
            {showTimeline && timeExtent && (
              <TimelineBrush
                events={allEvents}
                extent={timeExtent}
                win={timeWin ?? timeExtent}
                sel={timeSel}
                tz={tz}
                onWin={setTimeWin}
                onSel={setTimeSel}
                onReset={() => {
                  setTimeWin(null);
                  setTimeSel(null);
                }}
              />
            )}
            {sel?.kind === "media" && (
              <div className="gallery">
                {media.length === 0 && (
                  <div className="navhdr">Aucun média. Utilisez « 🖼 Média cache » sur un dossier de cache/profil.</div>
                )}
                {media.slice(0, shown).map((m, i) => (
                  <div className="mediacard" key={i}>
                    <div className="mediathumb" onClick={() => setZoomMedia(m)}>
                      {m.mime.startsWith("image/") ? (
                        <img src={`data:${m.mime};base64,${m.data}`} loading="lazy" alt={m.name} />
                      ) : (
                        <video src={`data:${m.mime};base64,${m.data}`} muted />
                      )}
                    </div>
                    <div className="mediameta">
                      <span className="medianame" title={m.name}>{m.name}</span>
                      <span className="mediasub">{m.mime} · {(m.size / 1024).toFixed(0)} Ko</span>
                      <button className="btn" title="Exporter" onClick={() => saveMediaItem(m)}>💾</button>
                    </div>
                  </div>
                ))}
                {media.length > shown && <MoreSentinel onMore={() => setShown((n) => n + 200)} left={media.length - shown} />}
              </div>
            )}
            {sel?.kind === "html" && (
              <div className="htmllist">
                {htmls.length === 0 && (
                  <div className="navhdr">Aucune page HTML. Utilisez « 🖼 Cache média/HTML ».</div>
                )}
                {htmls.map((h, i) => (
                  <div className="htmlrow" key={i} onClick={() => setHtmlView(h)}>
                    <div className="htmltitle">{h.title || "(sans titre)"}</div>
                    <div className="htmlsub">
                      {h.name} · {(h.size / 1024).toFixed(0)} Ko · {h.resources.length} ressources
                    </div>
                  </div>
                ))}
              </div>
            )}
            {view && sel?.kind === "medias" && (
              <div className="mediawrap">
                <div className="navhdr">
                  <button className="btn" onClick={loadThumbs}>🖼 Charger les vignettes (dossier de cache)</button>
                  <span className="count"> {Object.keys(thumbs).length} vignette(s) disponible(s) · {view.rows.length} média(s)</span>
                </div>
                <div className="gallery compact">
                  {view.rows.slice(0, shown).map((r, i) => {
                    const url = cellText(r.values["URL"]);
                    const th = thumbs[url];
                    const kind = cellText(r.values["Type"]);
                    return (
                      <div className="mediacard" key={i} title={url}>
                        <div className="mediathumb">
                          {th ? (
                            th.mime.startsWith("image/") ? (
                              <img src={`data:${th.mime};base64,${th.data}`} loading="lazy" alt="" />
                            ) : (
                              <video src={`data:${th.mime};base64,${th.data}`} muted />
                            )
                          ) : (
                            <span className="mediaplaceholder">{kind}</span>
                          )}
                        </div>
                        <div className="mediameta">
                          <span className="medianame">{cellText(r.values["Fichier"])}</span>
                          <span className="mediasub">
                            {cellText(r.values["Domaine"])} · {fmtCell(r.values["Date"], tz)}
                          </span>
                        </div>
                      </div>
                    );
                  })}
                </div>
                {view.rows.length > shown && <MoreSentinel onMore={() => setShown((n) => n + 200)} left={view.rows.length - shown} />}
              </div>
            )}
            {view && sel?.kind !== "media" && sel?.kind !== "html" && (
              <table style={{ width: totalWidth, tableLayout: "fixed" }}>
                <colgroup>
                  {order.map((oi) => (
                    <col key={view.columns[oi]} style={{ width: widths[oi] }} />
                  ))}
                </colgroup>
                <thead>
                  <tr>
                    {order.map((oi, idx) => {
                      const c = view.columns[oi];
                      const cls = [
                        dragInfo?.from === idx ? "dragging" : "",
                        dragInfo?.at === idx ? "drop-before" : "",
                        dragInfo && dragInfo.at === order.length && idx === order.length - 1 ? "drop-after" : "",
                      ].join(" ").trim();
                      return (
                        <th
                          key={c}
                          ref={(el) => {
                            thRefs.current[idx] = el;
                          }}
                          className={cls}
                          onMouseDown={(e) => {
                            if (e.button === 0)
                              dragRef.current = { from: idx, startX: e.clientX, active: false, to: idx };
                          }}
                          onClick={() => toggleSort(c)}
                          title="Glisser pour déplacer la colonne"
                        >
                          {colLabel(c)}
                          {sortCol === c ? (sortAsc ? " ▴" : " ▾") : ""}
                          <span
                            className="col-resizer"
                            onMouseDown={(e) => onResizeStart(e, oi)}
                            onDoubleClick={(e) => onResizeAutofit(e, oi)}
                            onClick={(e) => e.stopPropagation()}
                            title="Glisser pour redimensionner · double-clic pour ajuster à la largeur du texte"
                            style={{
                              position: "absolute",
                              top: 0,
                              right: 0,
                              width: 9,
                              height: "100%",
                              cursor: "col-resize",
                              userSelect: "none",
                            }}
                          />
                        </th>
                      );
                    })}
                  </tr>
                  <tr className="colfilter">
                    {order.map((oi) => {
                      const c = view.columns[oi];
                      return (
                        <th key={c} onMouseDown={(e) => e.stopPropagation()} onClick={(e) => e.stopPropagation()}>
                          <input
                            type="text"
                            placeholder="filtrer…"
                            value={colFilters[c] ?? ""}
                            onChange={(e) => setColFilters((f) => ({ ...f, [c]: e.target.value }))}
                          />
                        </th>
                      );
                    })}
                  </tr>
                </thead>
                <tbody>
                  {padTop > 0 && <tr style={{ height: padTop }} />}
                  {vItems.map((vi) => {
                    const r = displayed[vi.index];
                    if (!r) return null; // plage virtualisee transitoirement hors bornes (apres filtrage)
                    const sig = sigOf(r, view.columns);
                    const tg = tagBySig.get(sig);
                    const isSel = selected.has(sig);
                    return (
                      <tr
                        key={vi.index}
                        className={
                          (tg ? "tagged" : "") + (isSel ? " selected" : "") + (cursor === vi.index ? " cursor" : "")
                        }
                        aria-selected={isSel}
                        title={tg ? `${tg.label}${tg.note ? " — " + tg.note : ""}` : undefined}
                        onClick={(e) => toggleSelect(e, r, vi.index)}
                        onDoubleClick={() => setDetail(r)}
                        onContextMenu={(e) => openCtx(e, r)}
                      >
                        {order.map((oi, ci) => {
                          const c = view.columns[oi];
                          return (
                          <td
                            key={c}
                            title={
                              fmtColCell(c, r.values[c], tz) !== fmtCell(r.values[c], tz)
                                ? `${fmtCell(r.values[c], tz)} octets`
                                : fmtCell(r.values[c], tz)
                            }
                            style={
                              ci === 0 && tg
                                ? { boxShadow: `inset 4px 0 0 ${tg.color || "#f59e0b"}` }
                                : undefined
                            }
                          >
                            {ci === 0 && tg ? (
                              <span
                                style={{
                                  display: "inline-block",
                                  width: 8,
                                  height: 8,
                                  borderRadius: 2,
                                  background: tg.color || "#f59e0b",
                                  marginRight: 6,
                                  verticalAlign: "middle",
                                }}
                              />
                            ) : null}
                            {cellContent(fmtColCell(c, r.values[c], tz), c === "Mot-cle" ? undefined : cellText(r.values["Mot-cle"]))}
                          </td>
                          );
                        })}
                      </tr>
                    );
                  })}
                  {padBottom > 0 && <tr style={{ height: padBottom }} />}
                </tbody>
              </table>
            )}
          </div>

          <div className="status">
            <span className="statusmain">
              {view ? `${view.title} — SHA-256 : ` : "Prêt."}
              <span className="mono">{view?.sha ?? ""}</span>
            </span>
            {selected.size > 0 && <span>{selected.size} ligne{selected.size > 1 ? "s" : ""} sélectionnée{selected.size > 1 ? "s" : ""}</span>}
            {view && activeFilters.length > 0 && <span className="warn">filtres actifs</span>}
            <span>Fuseau : {tz === "UTC" ? "UTC" : "heure locale"}</span>
            {(caseInfo.numero || caseFile) && <span>Cas : {caseInfo.numero || caseFile.split(/[\\/]/).pop()}</span>}
          </div>
        </div>
      </div>

      {detail && view && (
        <Modal onClose={() => setDetail(null)} label="Détail de l'entrée"
          confirmClose={() => {
            const ex = tagBySig.get(sigOf(detail, view.columns));
            return tagNote === (ex?.note ?? "") || ask("Fermer sans enregistrer l'annotation ?", { title: "NavForensics", kind: "warning" });
          }}>
            <div className="detailhead">
              <h3>Détail de l'entrée</h3>
              <span className="muted">{detailIdx >= 0 ? `${detailIdx + 1} / ${displayed.length}` : ""}</span>
              <button className="btn small" disabled={detailIdx <= 0} onClick={() => stepDetail(-1)} title="Ligne précédente (←)">◀</button>
              <button className="btn small" disabled={detailIdx < 0 || detailIdx >= displayed.length - 1} onClick={() => stepDetail(1)} title="Ligne suivante (→)">▶</button>
            </div>
            {view.columns.filter((c) => !c.startsWith("_")).map((c) => {
              const txt = fmtColCell(c, detail.values[c], tz);
              return (
                <div className="field" key={c}>
                  <div className="k">
                    {c}
                    {txt && <button className="copybtn" onClick={() => copyText(fmtCell(detail.values[c], tz))} title="Copier la valeur">📋</button>}
                  </div>
                  <div className="v">
                    {cellContent(txt, c === "Mot-cle" ? undefined : cellText(detail.values["Mot-cle"]))}
                    {txt !== fmtCell(detail.values[c], tz) ? ` (${fmtCell(detail.values[c], tz)} octets)` : ""}
                  </div>
                </div>
              );
            })}
            {detail.raw.length > 0 && (
              <>
                <hr />
                <div className="k">Valeurs brutes (non converties)</div>
                {detail.raw.map(([k, v], i) => (
                  <div className="field" key={i}>
                    <span className="k">{k}</span> = <span className="mono">{v}</span>
                  </div>
                ))}
              </>
            )}
            <hr />
            <div className="k">Source</div>
            {(() => {
              const s = sourceForRow(detail);
              return (
                <>
                  <div className="field">
                    <div className="k">Navigateur</div>
                    <div className="v">{s.browser || "—"}</div>
                  </div>
                  <div className="field">
                    <div className="k">Chemin complet</div>
                    <div className="v mono">{s.path || "— (vue agrégée, chemin indisponible)"}</div>
                  </div>
                  <div className="field">
                    <div className="k">{detailVisit && !detailVisit[1] ? "Dernière visite (domaine)" : "Dernière visite"}</div>
                    <div className="v">
                      {detailVisit ? fmtCell({ t: "time", v: detailVisit[0] }, tz) : "— (aucune visite dans l'historique)"}
                    </div>
                  </div>
                  <div className="field">
                    <div className="k">Taille</div>
                    <div className="v">
                      {s.size != null ? `${(s.size / 1024).toFixed(0)} Ko (${s.size} o)` : "—"}
                    </div>
                  </div>
                </>
              );
            })()}
            <hr />
            <div className="k">Marquage d'investigation</div>
            <div className="tagbox">
              <div className="tagrow">
                <select
                  value={TAG_PRESETS.find((x) => x.name === tagLabel)?.name ?? ""}
                  onChange={(e) => {
                    const p = TAG_PRESETS.find((x) => x.name === e.target.value);
                    if (p) {
                      setTagLabel(p.name);
                      setTagColor(p.color);
                    }
                  }}
                >
                  <option value="">— modèle —</option>
                  {TAG_PRESETS.map((p) => (
                    <option key={p.name} value={p.name}>{p.name}</option>
                  ))}
                </select>
                <input
                  type="color"
                  value={tagColor}
                  onChange={(e) => setTagColor(e.target.value)}
                  title="Couleur de la balise"
                />
                <input
                  type="text"
                  value={tagLabel}
                  onChange={(e) => setTagLabel(e.target.value)}
                  placeholder="Nom de la balise"
                  style={{ flex: 1 }}
                />
              </div>
              <textarea
                value={tagNote}
                onChange={(e) => setTagNote(e.target.value)}
                placeholder="Annotation (facultatif)…"
                rows={2}
              />
              <div className="tagbtns">
                <button className="btn" onClick={applyTag}>🏷 Marquer</button>
                {tagBySig.has(sigOf(detail, view.columns)) && (
                  <button className="btn" onClick={clearTag}>Retirer le marquage</button>
                )}
                <button className="btn" onClick={() => setDetail(null)}>Fermer</button>
              </div>
            </div>
        </Modal>
      )}

      {showCase && (
        <Modal onClose={() => setShowCase(false)}>
            <h3>Informations du dossier</h3>
            {([
              ["Numéro de dossier / PV", "numero"],
              ["Examinateur", "examinateur"],
              ["Service", "service"],
              ["Observations", "notes"],
            ] as [string, keyof CaseInfo][]).map(([lab, key]) => (
              <div className="row" key={key}>
                <label>{lab}</label>
                <input
                  value={caseInfo[key]}
                  onChange={(e) => setCaseInfo({ ...caseInfo, [key]: e.target.value })}
                />
              </div>
            ))}
            <button className="btn" onClick={() => setShowCase(false)}>Enregistrer</button>
        </Modal>
      )}

      {srcForm && (
        <Modal onClose={() => setSrcForm(null)} label="Ajouter une source"
          confirmClose={() => (!srcForm.scelle.trim() && !srcForm.paths.length) || ask("Abandonner cette source ?", { title: "NavForensics", kind: "warning" })}>
            <h3>Ajouter une source (scellé)</h3>
            <div className="row">
              <label>Nom du scellé</label>
              <input value={srcForm.scelle} onChange={(e) => setSrcForm({ ...srcForm, scelle: e.target.value })} placeholder="ex. Scellé 1 — PC portable" />
            </div>
            <div className="row">
              <label>Type</label>
              <select value={srcForm.kind} onChange={(e) => setSrcForm({ ...srcForm, kind: e.target.value as SourceSpec["kind"], paths: [] })}>
                <option value="e01">Image(s) : E01, brute, VHD / VHDX, AD1</option>
                <option value="mobile">Extraction(s) téléphone : Cellebrite UFED (.zip, .ufdr), GrayKey (.zip)</option>
                <option value="dossier">Dossier(s)</option>
                <option value="fichiers">Fichiers</option>
                <option value="cache">Dossier(s) de cache</option>
              </select>
            </div>
            <div className="row">
              <label>Éléments</label>
              <button className="btn" onClick={() => pickSourcePaths(srcForm)}>Choisir…</button>
              <span className="lbl">{srcForm.paths.length ? `${srcForm.paths.length} sélectionné(s)` : "aucun"}</span>
            </div>
            {srcForm.paths.length > 0 && <div className="v" style={{ maxHeight: 120, overflow: "auto", fontSize: 12, whiteSpace: "pre" }}>{srcForm.paths.join("\n")}</div>}
            {(srcForm.kind === "e01" || srcForm.kind === "dossier" || srcForm.kind === "mobile") && (
              <label className="lbl">
                <input type="checkbox" checked={srcForm.deep} onChange={(e) => setSrcForm({ ...srcForm, deep: e.target.checked })} />{" "}
                Analyse approfondie : Tor dissimulé et liens .onion dans tous les documents (plus long)
              </label>
            )}
            {srcForm.kind === "e01" && (
              <label className="lbl">
                <input type="checkbox" checked={!!srcForm.swap} onChange={(e) => setSrcForm({ ...srcForm, swap: e.target.checked })} />{" "}
                Rechercher les liens .onion dans le fichier d'échange (pagefile.sys, swapfile.sys : plusieurs Go, plus long)
              </label>
            )}
            <div className="row">
              <button className="btn" disabled={!srcForm.paths.length || !srcForm.scelle.trim()} onClick={submitSource}>Ajouter</button>
              <button className="btn" onClick={() => setSrcForm(null)}>Annuler</button>
            </div>
        </Modal>
      )}

      {progress && (
        <div className="overlay busy" role="dialog" aria-live="polite">
          <div className="modal">
            <h3>{progress.title}</h3>
            <div className="spinner" aria-hidden="true" />
            <div className="v">{progress.cancelling ? "Annulation en cours…" : progress.message || "…"}</div>
            {progress.total > 0 ? <progress value={progress.done} max={progress.total} /> : <progress />}
            <div className="k">
              Temps écoulé :{" "}
              {(() => {
                const s = Math.floor((Date.now() - progress.start) / 1000);
                return `${String(Math.floor(s / 60)).padStart(2, "0")}:${String(s % 60).padStart(2, "0")}`;
              })()}
            </div>
            <div className="k">Une grosse image peut prendre plusieurs minutes ; le compteur prouve que le traitement continue.</div>
            <div className="tagbtns">
              <button
                className="btn"
                disabled={progress.cancelling}
                onClick={() => {
                  api.cancelLoad().catch(() => {});
                  setProgress((p) => (p ? { ...p, cancelling: true } : p));
                }}
                title="Arrête le chargement ; rien de ce chargement n'est conservé"
              >✖ Annuler</button>
            </div>
          </div>
        </div>
      )}

      {showHelp && <HelpModal version={appVersion} onClose={() => setShowHelp(false)} />}

      {showFxPrompt && (
        <Modal onClose={() => setShowFxPrompt(false)}>
            <h3>Mots de passe Firefox — déchiffrement</h3>
            <div className="v" style={{ marginBottom: 8 }}>
              Déchiffre les identifiants enregistrés (<span className="mono">key4.db</span> + <span className="mono">logins.json</span>). Laissez le champ vide s'il n'y a pas de mot de passe maître. Lecture seule sur copie.
            </div>
            <label className="k">Mot de passe maître (optionnel)</label>
            <input
              type="password"
              value={fxPromptVal}
              onChange={(e) => setFxPromptVal(e.target.value)}
              placeholder="(vide si aucun)"
              autoFocus
              onKeyDown={(e) => { if (e.key === "Enter") runFxDecrypt(); }}
            />
            <div className="v" style={{ margin: "8px 0", fontSize: 12 }}>
              Profil : {fxDir ? <span className="mono">{fxDir}</span> : "profils Firefox chargés (auto)"}
            </div>
            <div className="tagbtns">
              <button
                className="btn"
                onClick={async () => {
                  const d = await open({ directory: true, title: "Dossier de profil Firefox (key4.db + logins.json)" });
                  if (d && !Array.isArray(d)) setFxDir(d);
                }}
              >📁 Choisir un profil…</button>
              {fxDir && <button className="btn" onClick={() => setFxDir(null)}>↺ Auto</button>}
              <button className="btn" onClick={runFxDecrypt}>🔓 Déchiffrer</button>
              <button className="btn" onClick={() => setShowFxPrompt(false)}>Annuler</button>
            </div>
        </Modal>
      )}

      {showSources && (
        <Modal wide onClose={() => setShowSources(false)}>
            <h3>Sources chargées — forcer le navigateur</h3>
            <div className="note">
              Corrige le navigateur d'un scellé quand le chemin ne permet pas de le déduire
              (fichier isolé). Le changement reclasse l'arborescence et s'applique au rapport.
            </div>
            {over.length === 0 && <div className="navhdr">Aucune source chargée.</div>}
            {over.map((o, ai) => (
              <div className="srcrow" key={ai}>
                <div className="srcinfo">
                  <div className="srcname">🗂 {o.evidence} <span className="count">[{o.kind}]</span></div>
                  <div className="srcpath mono">{o.path || "—"}</div>
                  <div className="srcmeta mono">
                    Version : {o.version || "—"} · Installé :{" "}
                    {o.installed != null
                      ? fmtCell({ t: "time", v: o.installed }, tz)
                      : "—"}
                  </div>
                </div>
                <input
                  list="browserlist"
                  value={browserDraft[ai] ?? o.browser}
                  onChange={(e) => setBrowserDraft({ ...browserDraft, [ai]: e.target.value })}
                />
                <button className="btn" onClick={() => applyBrowser(ai)}>Appliquer</button>
              </div>
            ))}
            <datalist id="browserlist">
              {BROWSER_PRESETS.map((b) => (
                <option key={b} value={b} />
              ))}
            </datalist>
            <button className="btn" onClick={() => setShowSources(false)}>Fermer</button>
        </Modal>
      )}

      {ctxMenu && view && (
        <div
          className="ctxoverlay"
          onClick={() => setCtxMenu(null)}
          onContextMenu={(e) => {
            e.preventDefault();
            setCtxMenu(null);
          }}
        >
          <div
            className="ctxmenu"
            style={{ left: ctxMenu.x, top: ctxMenu.y }}
            onClick={(e) => e.stopPropagation()}
          >
            <div
              className="ctxitem"
              onClick={() => {
                const rows = selected.size > 0 ? selectedRows() : [ctxMenu.row];
                setTagModalRows(rows);
                setCtxMenu(null);
              }}
            >
              🏷 Marquer{selected.size > 1 ? ` la sélection (${selected.size})` : "…"}
            </div>
            {sel?.kind === "identity" && (
              <div
                className="ctxitem"
                onClick={() => {
                  const rows = selected.size > 0 ? selectedRows() : [ctxMenu.row];
                  addIdentityToReport(rows);
                  setCtxMenu(null);
                }}
              >
                ➕ Ajouter au rapport
                {selected.size > 1 ? ` (${selected.size})` : ""}
              </div>
            )}
            <div
              className="ctxitem"
              onClick={() =>
                untagRows(
                  selected.size > 0
                    ? Array.from(selected)
                    : [sigOf(ctxMenu.row, view.columns)]
                )
              }
            >
              ✖ Retirer le marquage
            </div>
            <div
              className="ctxitem"
              onClick={() => copyUrls(selected.size > 0 ? selectedRows() : [ctxMenu.row])}
            >
              📋 Copier l'URL{selected.size > 1 ? "s" : ""}
            </div>
            <div
              className="ctxitem"
              onClick={() => copyRows(selected.size > 0 ? selectedRows() : [ctxMenu.row])}
            >
              📄 Copier {selected.size > 1 ? `les ${selected.size} lignes` : "la ligne"}
            </div>
            <div
              className="ctxitem"
              onClick={() => {
                setDetail(ctxMenu.row);
                setCtxMenu(null);
              }}
            >
              🔍 Détails
            </div>
            {(() => {
              const o = originOf(ctxMenu.row);
              return o && (
                <div
                  className="ctxitem"
                  onClick={() => goToOrigin(o)}
                  title="Ouvre la catégorie d'origine dans la colonne de gauche et sélectionne la ligne, avec toutes ses colonnes"
                >
                  📂 Aller à l'emplacement
                </div>
              );
            })()}
          </div>
        </div>
      )}

      {tagModalRows && (
        <Modal onClose={() => setTagModalRows(null)} label="Marquer"
          confirmClose={() => !tagNote.trim() || ask("Fermer sans appliquer le marquage ?", { title: "NavForensics", kind: "warning" })}>
            <h3>Marquer {tagModalRows.length} élément{tagModalRows.length > 1 ? "s" : ""}</h3>
            <div className="tagbox">
              <div className="tagrow">
                <select
                  value={TAG_PRESETS.find((x) => x.name === tagLabel)?.name ?? ""}
                  onChange={(e) => {
                    const p = TAG_PRESETS.find((x) => x.name === e.target.value);
                    if (p) {
                      setTagLabel(p.name);
                      setTagColor(p.color);
                    }
                  }}
                >
                  <option value="">— modèle —</option>
                  {TAG_PRESETS.map((p) => (
                    <option key={p.name} value={p.name}>{p.name}</option>
                  ))}
                </select>
                <input type="color" value={tagColor} onChange={(e) => setTagColor(e.target.value)} />
                <input
                  type="text"
                  value={tagLabel}
                  onChange={(e) => setTagLabel(e.target.value)}
                  placeholder="Nom de la balise"
                  style={{ flex: 1 }}
                />
              </div>
              <textarea
                value={tagNote}
                onChange={(e) => setTagNote(e.target.value)}
                placeholder="Annotation (facultatif)…"
                rows={2}
              />
              <div className="tagbtns">
                <button className="btn" onClick={() => applyTagToRows(tagModalRows)}>🏷 Appliquer</button>
                <button className="btn" onClick={() => setTagModalRows(null)}>Annuler</button>
              </div>
            </div>
        </Modal>
      )}

      {showReportOpts && (
        <Modal onClose={() => setShowReportOpts(false)}>
            <h3>Exports — choix des résultats</h3>
            <label className="optrow">
              <input
                type="checkbox"
                checked={reportOpts.only_tagged}
                onChange={(e) => setReportOpts({ ...reportOpts, only_tagged: e.target.checked })}
              />{" "}
              Uniquement les éléments marqués (+ données du dossier)
            </label>
            <hr />
            <div className="k">Sections à inclure</div>
            {/* Tout cocher / tout décocher : sections et résultats supplémentaires */}
            <label className="optrow" style={{ fontWeight: 600 }}>
              <input
                type="checkbox"
                disabled={reportOpts.only_tagged}
                checked={allChecked}
                ref={(el) => {
                  if (el) el.indeterminate = !allChecked && !noneChecked;
                }}
                onChange={(e) => setAllExport(e.target.checked)}
              />{" "}
              Tout cocher / tout décocher
            </label>
            {REPORT_SECTIONS.map(([k, lab]) => (
              <label key={k} className="optrow">
                <input
                  type="checkbox"
                  disabled={reportOpts.only_tagged}
                  checked={reportOpts[k]}
                  onChange={(e) => setReportOpts({ ...reportOpts, [k]: e.target.checked })}
                />{" "}
                {lab}
              </label>
            ))}
            <div className="k" style={{ marginTop: 8 }}>Résultats supplémentaires</div>
            {viewChoices.map(([k, lab]) => (
              <label key={k} className="optrow">
                <input
                  type="checkbox"
                  disabled={reportOpts.only_tagged}
                  checked={reportOpts.include_views.includes(k)}
                  onChange={(e) =>
                    setReportOpts((o) => ({
                      ...o,
                      include_views: e.target.checked ? [...o.include_views, k] : o.include_views.filter((x) => x !== k),
                    }))
                  }
                />{" "}
                {lab.replace("Reseaux sociaux - ", "Réseaux sociaux — ")}
              </label>
            ))}
            <hr />
            <div className="optrow">
              <span className="k">Éléments d'identité retenus : </span>
              {identityPick.length === 0 ? (
                <span className="muted">
                  aucun (clic droit sur la vue Identité → « Ajouter au rapport »)
                </span>
              ) : (
                <>
                  <b>{identityPick.length}</b> sélectionné
                  {identityPick.length > 1 ? "s" : ""}{" "}
                  <button className="btn small" onClick={() => setIdentityPick([])}>
                    Vider
                  </button>
                </>
              )}
            </div>
            <div className="tagbtns">
              <button className="btn" onClick={() => exportReport("html")}>
                📄 Générer HTML
              </button>
              <button className="btn" onClick={() => exportReport("pdf")}>
                📑 Générer PDF
              </button>
              <button className="btn" onClick={exportResultsXlsx} title="Une feuille par résultat coché (sans limite de lignes)">
                📊 Classeur XLSX
              </button>
              <button className="btn" onClick={exportSqlite} title="Base SQLite complète + une table res_… par résultat coché">
                🗄️ Base SQLite
              </button>
              <button className="btn" onClick={() => setShowReportOpts(false)}>
                Fermer
              </button>
            </div>
        </Modal>
      )}

      {showKw && (
        <KeywordModal lists={kwLists} setLists={setKwLists} onSearch={runKeywordSearch} onClose={() => setShowKw(false)} />
      )}

      {htmlView && <HtmlViewModal page={htmlView} onClose={() => setHtmlView(null)} />}

      {zoomMedia && (
        <Modal wide onClose={() => setZoomMedia(null)}>
            <h3>
              {zoomMedia.name} <span className="count">({zoomMedia.mime})</span>
            </h3>
            <div className="zoomwrap">
              {zoomMedia.mime.startsWith("image/") ? (
                <img src={`data:${zoomMedia.mime};base64,${zoomMedia.data}`} alt={zoomMedia.name} />
              ) : (
                <video src={`data:${zoomMedia.mime};base64,${zoomMedia.data}`} controls />
              )}
            </div>
            <div className="tagbtns">
              <button className="btn" onClick={() => saveMediaItem(zoomMedia)}>💾 Exporter</button>
              <button className="btn" onClick={() => setZoomMedia(null)}>Fermer</button>
            </div>
        </Modal>
      )}
    </div>
  );
}

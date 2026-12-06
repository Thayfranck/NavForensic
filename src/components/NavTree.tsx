/** Colonne « Résultats » : entrées regroupées par thème, repliables, filtrables. */

export interface NavNode {
  key: string;
  label: string;
  /** Nombre d'éléments ; absent = entrée toujours affichée, sans compteur. */
  count?: number;
  tip?: string;
  on?: boolean;
  flag?: boolean;
  disabled?: boolean;
  /** Toujours affichée, même à zéro (entrée qui déclenche un traitement, ex. déchiffrement). */
  keep?: boolean;
  onClick?: () => void;
  /** Sous-entrées : dépliées si `key` n'est pas dans `collapsed`. */
  children?: NavNode[];
}

export interface NavGroup {
  key: string;
  label: string;
  nodes: NavNode[];
}

/** Comparaison sans casse ni accents. */
export const fold = (s: string) =>
  s.normalize("NFD").replace(/[̀-ͯ]/g, "").toLowerCase();

export function NavTree({
  groups,
  collapsed,
  toggle,
  query,
  showEmpty,
}: {
  groups: NavGroup[];
  collapsed: Set<string>;
  toggle: (k: string) => void;
  query: string;
  showEmpty: boolean;
}) {
  const q = fold(query.trim());
  // Nœud conservé : non vide (ou vides affichés) et correspondant à la recherche,
  // lui-même ou l'une de ses sous-entrées.
  const prune = (n: NavNode, parentHit: boolean): NavNode | null => {
    const hit = parentHit || !q || fold(n.label).includes(q);
    const kids = (n.children ?? []).map((c) => prune(c, hit)).filter((c): c is NavNode => c !== null);
    const empty = n.count === 0 && !n.disabled && !n.keep;
    if (empty && !showEmpty && kids.length === 0) return null;
    if (!hit && kids.length === 0) return null;
    return { ...n, children: n.children ? kids : undefined };
  };

  const render = (n: NavNode, depth: number) => {
    const hasKids = !!n.children?.length;
    const open = hasKids && (q !== "" || !collapsed.has(n.key));
    const cls = [
      "node",
      depth === 0 ? "top" : depth === 1 ? "child" : "child2",
      n.on ? "sel" : "",
      n.flag ? "flag" : "",
      n.count === 0 ? "empty" : "",
      n.disabled ? "disabled" : "",
    ].join(" ");
    return (
      <div key={n.key}>
        <div
          className={cls}
          title={n.tip}
          role="treeitem"
          aria-selected={!!n.on}
          aria-expanded={hasKids ? open : undefined}
          tabIndex={n.disabled ? -1 : 0}
          onClick={() => (n.disabled ? undefined : n.onClick ? n.onClick() : hasKids && toggle(n.key))}
          onKeyDown={(e) => {
            if (n.disabled) return;
            if (e.key === "Enter" || e.key === " ") {
              e.preventDefault();
              (n.onClick ?? (() => hasKids && toggle(n.key)))();
            } else if (hasKids && ((e.key === "ArrowRight" && !open) || (e.key === "ArrowLeft" && open))) {
              e.preventDefault();
              toggle(n.key);
            }
          }}
        >
          {hasKids ? (
            <span
              className="chev"
              onClick={(e) => {
                e.stopPropagation();
                toggle(n.key);
              }}
            >
              {open ? "▾" : "▸"}
            </span>
          ) : null}
          {n.label}
          {n.count !== undefined && <span className="count"> ({n.count})</span>}
        </div>
        {open && n.children!.map((c) => render(c, depth + 1))}
      </div>
    );
  };

  const shown = groups
    .map((g) => ({ ...g, nodes: g.nodes.map((n) => prune(n, fold(g.label).includes(q) && q !== "")).filter((n): n is NavNode => n !== null) }))
    .filter((g) => g.nodes.length > 0);

  return (
    <div role="tree" aria-label="Résultats">
      {shown.map((g) => {
        const k = "grp:" + g.key;
        const open = q !== "" || !collapsed.has(k);
        const total = g.nodes.reduce((a, n) => a + (n.count ?? 0), 0);
        return (
          <div key={g.key}>
            <div
              className="navgrp"
              role="treeitem"
              aria-expanded={open}
              tabIndex={0}
              onClick={() => toggle(k)}
              onKeyDown={(e) => (e.key === "Enter" || e.key === " ") && (e.preventDefault(), toggle(k))}
            >
              <span className="chev">{open ? "▾" : "▸"}</span>
              {g.label}
              {total > 0 && <span className="count"> {total}</span>}
            </div>
            {open && g.nodes.map((n) => render(n, 0))}
          </div>
        );
      })}
      {shown.length === 0 && <div className="navhdr">Aucune entrée{q ? " ne correspond" : ""}.</div>}
    </div>
  );
}

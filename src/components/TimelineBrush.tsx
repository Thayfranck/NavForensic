import { useEffect, useMemo, useRef, useState } from "react";

export type TLEvent = { t: number; type: string };

export const TL_PALETTE = ["#4285F4", "#DB4437", "#0F9D58", "#F4B400", "#AB47BC", "#00ACC1", "#FF7043", "#795548"];
export const MOIS_FR = ["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."];

/** Graduations de dates adaptées au zoom (années → mois → jours → heures). */
export function genTicks(a: number, b: number, useUTC: boolean): { t: number; label: string }[] {
  const out: { t: number; label: string }[] = [];
  const span = b - a;
  const day = 86400000;
  const p2 = (n: number) => String(n).padStart(2, "0");
  const Y = (t: number) => (useUTC ? new Date(t).getUTCFullYear() : new Date(t).getFullYear());
  const Mo = (t: number) => (useUTC ? new Date(t).getUTCMonth() : new Date(t).getMonth());
  const Da = (t: number) => (useUTC ? new Date(t).getUTCDate() : new Date(t).getDate());
  const Ho = (t: number) => (useUTC ? new Date(t).getUTCHours() : new Date(t).getHours());
  const Mi = (t: number) => (useUTC ? new Date(t).getUTCMinutes() : new Date(t).getMinutes());
  const mk = (y: number, mo: number, da: number, h = 0, mi = 0) =>
    useUTC ? Date.UTC(y, mo, da, h, mi) : new Date(y, mo, da, h, mi).getTime();

  if (span > 1095 * day) {
    const cand = [1, 2, 5, 10, 25, 50, 100];
    const y0 = Y(a), y1 = Y(b);
    let step = 1;
    for (const s of cand) { step = s; if ((y1 - y0) / s <= 8) break; }
    for (let y = Math.ceil(y0 / step) * step; mk(y, 0, 1) <= b; y += step) {
      const t = mk(y, 0, 1);
      if (t >= a) out.push({ t, label: String(y) });
    }
  } else if (span > 75 * day) {
    const cand = [1, 2, 3, 6];
    let step = 1;
    const tot = span / (30.44 * day);
    for (const s of cand) { step = s; if (tot / s <= 8) break; }
    let y = Y(a), mo = Math.ceil(Mo(a) / step) * step;
    while (mo > 11) { mo -= 12; y++; }
    for (let t = mk(y, mo, 1); t <= b; mo += step, (mo > 11 ? ((mo -= 12), y++) : 0), t = mk(y, mo, 1)) {
      if (t >= a) out.push({ t, label: `${MOIS_FR[((mo % 12) + 12) % 12]} ${y}` });
    }
  } else if (span > 2 * day) {
    const cand = [1, 2, 5, 10];
    let step = 1;
    const tot = span / day;
    for (const s of cand) { step = s; if (tot / s <= 9) break; }
    const mid = mk(Y(a), Mo(a), Da(a));
    for (let t = mid; t <= b; t += step * day) {
      if (t >= a) out.push({ t, label: `${p2(Da(t))}/${p2(Mo(t) + 1)}` });
    }
  } else {
    const cand = [60000, 5 * 60000, 15 * 60000, 30 * 60000, 3600000, 3 * 3600000, 6 * 3600000, 12 * 3600000];
    let step = 3600000;
    for (const s of cand) { step = s; if (span / s <= 9) break; }
    for (let t = Math.ceil(a / step) * step; t <= b; t += step) {
      const lbl = Ho(t) === 0 && Mi(t) === 0 ? `${p2(Da(t))}/${p2(Mo(t) + 1)}` : `${p2(Ho(t))}:${p2(Mi(t))}`;
      out.push({ t, label: lbl });
    }
  }
  return out;
}

/**
 * Timeline interactive (type Cellebrite / Google Trends) : courbes d'activité
 * par type d'évènement, axe de dates adaptatif au zoom, brosse de sélection
 * pour filtrer, zoom molette/boutons/double-clic jusqu'au jour et au-delà.
 */
export function TimelineBrush({
  events,
  extent,
  win,
  sel,
  tz,
  onWin,
  onSel,
  onReset,
}: {
  events: TLEvent[];
  extent: [number, number];
  win: [number, number];
  sel: [number, number] | null;
  tz: string;
  onWin: (w: [number, number]) => void;
  onSel: (s: [number, number] | null) => void;
  onReset: () => void;
}) {
  const svgRef = useRef<SVGSVGElement>(null);
  const dragRef = useRef<{ t0: number; moved: boolean } | null>(null);
  const panRef = useRef<{ x: number; win: [number, number] } | null>(null);
  const [grab, setGrab] = useState(false);
  const [hover, setHover] = useState<{ frac: number; t: number; i: number } | null>(null);
  const N = 120;
  const [winMin, winMax] = win;
  const span = Math.max(1, winMax - winMin);
  const useUTC = tz === "UTC";
  // Au-delà d'un certain niveau de zoom (fenêtre ≤ 3 jours), on passe des
  // courbes lissées à des barres verticales, plus précises tranche par tranche.
  const barMode = span <= 3 * 86400000;

  // Types les plus fréquents (max 7 séries), + comptes par tranche.
  const { series, total, maxY } = useMemo(() => {
    const totByType = new Map<string, number>();
    for (const e of events) {
      if (e.t < winMin || e.t > winMax) continue;
      totByType.set(e.type, (totByType.get(e.type) || 0) + 1);
    }
    const top = [...totByType.entries()].sort((a, b) => b[1] - a[1]).slice(0, 7).map((x) => x[0]);
    const idx = new Map(top.map((ty, i) => [ty, i]));
    const ser = top.map(() => new Array(N).fill(0));
    const tot = new Array(N).fill(0);
    for (const e of events) {
      if (e.t < winMin || e.t > winMax) continue;
      let i = Math.floor(((e.t - winMin) / span) * N);
      if (i >= N) i = N - 1;
      if (i < 0) i = 0;
      tot[i]++;
      const si = idx.get(e.type);
      if (si !== undefined) ser[si][i]++;
    }
    let my = 1;
    for (const v of tot) if (v > my) my = v;
    return { series: top.map((ty, i) => ({ type: ty, counts: ser[i] })), total: tot, maxY: my };
  }, [events, winMin, winMax, span]);

  const ticks = useMemo(() => genTicks(winMin, winMax, useUTC), [winMin, winMax, useUTC]);

  const fmt = (ms: number) => {
    const d = new Date(ms);
    const p = (n: number) => String(n).padStart(2, "0");
    return useUTC
      ? `${p(d.getUTCDate())}-${p(d.getUTCMonth() + 1)}-${d.getUTCFullYear()} ${p(d.getUTCHours())}:${p(d.getUTCMinutes())}Z`
      : `${p(d.getDate())}-${p(d.getMonth() + 1)}-${d.getFullYear()} ${p(d.getHours())}:${p(d.getMinutes())}`;
  };
  const xCenter = (i: number) => (i + 0.5) * (1000 / N);
  const yOf = (c: number) => 90 - (c / maxY) * 82;
  const path = (counts: number[]) =>
    counts.map((c, i) => `${i === 0 ? "M" : "L"}${xCenter(i).toFixed(1)},${yOf(c).toFixed(1)}`).join(" ");
  const areaPath = (counts: number[]) =>
    `M0,90 ` + counts.map((c, i) => `L${xCenter(i).toFixed(1)},${yOf(c).toFixed(1)}`).join(" ") + ` L1000,90 Z`;

  const fracFromClientX = (clientX: number) => {
    const rect = svgRef.current!.getBoundingClientRect();
    return Math.min(1, Math.max(0, (clientX - rect.left) / rect.width));
  };
  const timeAt = (clientX: number) => winMin + fracFromClientX(clientX) * span;
  const xOf = (t: number) => ((t - winMin) / span) * 1000;

  const updateHover = (clientX: number) => {
    const rect = svgRef.current?.getBoundingClientRect();
    if (!rect) return;
    const frac = Math.min(1, Math.max(0, (clientX - rect.left) / rect.width));
    let i = Math.floor(frac * N);
    if (i >= N) i = N - 1;
    if (i < 0) i = 0;
    setHover({ frac, t: winMin + frac * span, i });
  };
  const onDown = (e: React.PointerEvent) => {
    (e.target as Element).setPointerCapture?.(e.pointerId);
    // clic droit (ou molette) = déplacement de la fenêtre (curseur main)
    if (e.button === 2 || e.button === 1) {
      panRef.current = { x: e.clientX, win: [winMin, winMax] };
      setGrab(true);
      return;
    }
    dragRef.current = { t0: timeAt(e.clientX), moved: false };
  };
  const onMove = (e: React.PointerEvent) => {
    if (panRef.current) {
      const rect = svgRef.current?.getBoundingClientRect();
      if (!rect) return;
      const dt = -((e.clientX - panRef.current.x) / rect.width) * span;
      let a = panRef.current.win[0] + dt;
      let b = panRef.current.win[1] + dt;
      if (a < extent[0]) { a = extent[0]; b = a + span; }
      if (b > extent[1]) { b = extent[1]; a = b - span; }
      onWin([a, b]);
      return;
    }
    if (dragRef.current) {
      const t1 = timeAt(e.clientX);
      dragRef.current.moved = true;
      onSel([Math.min(dragRef.current.t0, t1), Math.max(dragRef.current.t0, t1)]);
      return;
    }
    updateHover(e.clientX);
  };
  const onUp = () => {
    if (dragRef.current && !dragRef.current.moved) onSel(null);
    dragRef.current = null;
    panRef.current = null;
    setGrab(false);
  };

  useEffect(() => {
    const el = svgRef.current;
    if (!el) return;
    const onWheel = (e: WheelEvent) => {
      e.preventDefault();
      const center = winMin + fracFromClientX(e.clientX) * span;
      const frac = (center - winMin) / span;
      const factor = e.deltaY < 0 ? 0.75 : 1.33;
      const extSpan = extent[1] - extent[0];
      const newSpan = Math.min(extSpan, Math.max(60000, span * factor));
      let a = center - frac * newSpan;
      let b = a + newSpan;
      if (a < extent[0]) { a = extent[0]; b = a + newSpan; }
      if (b > extent[1]) { b = extent[1]; a = b - newSpan; }
      onWin([Math.max(extent[0], a), Math.min(extent[1], b)]);
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  }, [winMin, winMax, span, extent, onWin]);

  const selX1 = sel ? xOf(Math.max(sel[0], winMin)) : 0;
  const selX2 = sel ? xOf(Math.min(sel[1], winMax)) : 0;

  // barres empilées par série (mode zoom précis)
  const barW = (1000 / N) * 0.82;
  const bars: React.ReactNode[] = [];
  if (barMode) {
    for (let i = 0; i < N; i++) {
      const tt = total[i];
      if (!tt) continue;
      let acc = 0;
      const x = xCenter(i) - barW / 2;
      for (let si = 0; si < series.length; si++) {
        const c = series[si].counts[i];
        if (!c) continue;
        const yTop = yOf(acc + c);
        const h = Math.max(0.6, yOf(acc) - yTop);
        bars.push(
          <rect key={`${i}-${si}`} x={x.toFixed(1)} y={yTop.toFixed(1)} width={barW.toFixed(1)} height={h.toFixed(1)} className="tlbarrect" style={{ fill: TL_PALETTE[si % TL_PALETTE.length] }} />
        );
        acc += c;
      }
    }
  }

  // infobulle au survol
  const hoverInfo = hover
    ? {
        t: hover.t,
        tot: total[hover.i] || 0,
        parts: series
          .map((s, si) => ({ type: s.type, c: s.counts[hover.i] || 0, color: TL_PALETTE[si % TL_PALETTE.length] }))
          .filter((p) => p.c > 0),
      }
    : null;

  return (
    <div className="tlbrush">
      <div className="tlbar">
        <button className="btn small" disabled={!sel} onClick={() => { if (sel) { onWin([Math.max(extent[0], sel[0]), Math.min(extent[1], sel[1])]); onSel(null); } }}>🔍 Zoom sélection</button>
        <button className="btn small" onClick={() => {
          const c = (winMin + winMax) / 2; const extSpan = extent[1] - extent[0]; const ns = Math.min(extSpan, span * 2);
          let a = c - ns / 2, b = c + ns / 2;
          if (a < extent[0]) { a = extent[0]; b = a + ns; } if (b > extent[1]) { b = extent[1]; a = b - ns; }
          onWin([Math.max(extent[0], a), Math.min(extent[1], b)]);
        }}>− Dézoomer</button>
        <button className="btn small" onClick={onReset}>⤢ Tout afficher</button>
        <span className="tlinfo">Fenêtre : <b>{fmt(winMin)}</b> → <b>{fmt(winMax)}</b></span>
        {sel && <span className="tlsel">Sélection : {fmt(sel[0])} → {fmt(sel[1])}</span>}
        <span className="tllegend">
          {series.map((s, i) => (
            <span key={i} className="tllg"><i style={{ background: TL_PALETTE[i % TL_PALETTE.length] }} />{s.type}</span>
          ))}
        </span>
      </div>
      <div className="tlsvgwrap">
      <svg
        ref={svgRef}
        className="tlsvg"
        viewBox="0 0 1000 100"
        preserveAspectRatio="none"
        style={{ cursor: grab ? "grabbing" : "crosshair" }}
        onPointerDown={onDown}
        onPointerMove={onMove}
        onPointerUp={onUp}
        onPointerLeave={() => setHover(null)}
        onContextMenu={(e) => e.preventDefault()}
        onDoubleClick={(e) => {
          const center = timeAt(e.clientX);
          const ns = Math.max(60000, span / 4);
          const a = Math.max(extent[0], center - ns / 2);
          const b = Math.min(extent[1], a + ns);
          onWin([a, b]);
        }}
      >
        <rect x={0} y={0} width={1000} height={100} className="tlbg" />
        {ticks.map((tk, i) => {
          const x = xOf(tk.t);
          return <line key={i} x1={x} y1={0} x2={x} y2={90} className="tlgrid" />;
        })}
        {sel && selX2 > selX1 && <rect x={selX1} y={0} width={selX2 - selX1} height={90} className="tlselrect" />}
        {barMode ? (
          bars
        ) : (
          <>
            <path d={areaPath(total)} className="tlarea" />
            {series.map((s, i) => (
              <path key={i} d={path(s.counts)} className="tlline" style={{ stroke: TL_PALETTE[i % TL_PALETTE.length] }} />
            ))}
          </>
        )}
        {hover && <line x1={(hover.frac * 1000).toFixed(1)} y1={0} x2={(hover.frac * 1000).toFixed(1)} y2={90} className="tlcursor" />}
        <line x1={0} y1={90} x2={1000} y2={90} className="tlaxis" />
      </svg>
      {hoverInfo && (
        <div
          className="tltip"
          style={{ left: `${(hover!.frac * 100).toFixed(1)}%` }}
        >
          <div className="tltipd">{fmt(hoverInfo.t)}</div>
          <div className="tltipn"><b>{hoverInfo.tot}</b> consultation{hoverInfo.tot > 1 ? "s" : ""}</div>
          {hoverInfo.parts.length > 1 &&
            hoverInfo.parts.slice(0, 6).map((p, k) => (
              <div key={k} className="tltipr"><i style={{ background: p.color }} />{p.type} : {p.c}</div>
            ))}
        </div>
      )}
      </div>
      <div className="tlticks">
        {ticks.map((tk, i) => (
          <span key={i} className="tltick" style={{ left: (xOf(tk.t) / 10).toFixed(2) + "%" }}>{tk.label}</span>
        ))}
      </div>
      <div className="tlhint">glisser = sélectionner · clic droit = déplacer · molette = zoomer · double-clic = affiner{barMode ? " · mode barres (zoom précis)" : ""} · {events.length} évènements</div>
    </div>
  );
}

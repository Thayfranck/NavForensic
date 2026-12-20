import { useEffect, useRef } from "react";
import L from "leaflet";
import "leaflet/dist/leaflet.css";
import markerIcon2x from "leaflet/dist/images/marker-icon-2x.png";
import markerIcon from "leaflet/dist/images/marker-icon.png";
import markerShadow from "leaflet/dist/images/marker-shadow.png";

// Corrige les icônes de marqueur avec Vite : sans cette suppression, Leaflet préfixe l'adresse déjà complète.
delete (L.Icon.Default.prototype as { _getIconUrl?: unknown })._getIconUrl;
L.Icon.Default.mergeOptions({
  iconRetinaUrl: markerIcon2x,
  iconUrl: markerIcon,
  shadowUrl: markerShadow,
});

export type GeoPoint = { lat: number; lon: number; label: string; url: string };

/**
 * Carte Leaflet situant tous les points. Le fond OpenStreetMap n'est demandé qu'après accord
 * (`online`) : les tuiles chargées révèlent la zone consultée.
 */
export function GeoMap({ points, online, onOnline, onOpen }: {
  points: GeoPoint[];
  online: boolean;
  onOnline: () => void;
  onOpen: (u: string) => void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const mapRef = useRef<L.Map | null>(null);
  const layerRef = useRef<L.LayerGroup | null>(null);
  useEffect(() => {
    if (!ref.current) return;
    if (!mapRef.current) {
      mapRef.current = L.map(ref.current);
      mapRef.current.setMaxZoom(19);
      layerRef.current = L.layerGroup().addTo(mapRef.current);
    }
    const map = mapRef.current;
    const layer = layerRef.current!;
    layer.clearLayers();
    const latlngs: L.LatLngExpression[] = [];
    for (const p of points) {
      const esc = p.label.replace(/[&<>]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;" }[c] as string));
      const m = L.marker([p.lat, p.lon]);
      m.bindPopup(
        `<b>${esc || "Point"}</b><br>${p.lat.toFixed(5)}, ${p.lon.toFixed(5)}` +
          (p.url ? `<br><a href="#" class="nf-osm">Ouvrir dans le navigateur</a>` : "")
      );
      m.on("popupopen", (e) => {
        const a = (e.popup.getElement() as HTMLElement | null)?.querySelector(".nf-osm");
        if (a) a.addEventListener("click", (ev) => { ev.preventDefault(); onOpen(p.url); });
      });
      m.addTo(layer);
      latlngs.push([p.lat, p.lon]);
    }
    if (latlngs.length) map.fitBounds(latlngs as L.LatLngBoundsExpression, { padding: [30, 30], maxZoom: 14 });
    else map.setView([20, 0], 2);
    setTimeout(() => map.invalidateSize(), 60);
  }, [points, onOpen]);
  useEffect(() => {
    if (!online || !mapRef.current) return;
    const tiles = L.tileLayer("https://tile.openstreetmap.org/{z}/{x}/{y}.png", {
      maxZoom: 19,
      attribution: "© OpenStreetMap",
    }).addTo(mapRef.current);
    return () => { tiles.remove(); };
  }, [online]);
  return (
    <div className="geomapwrap">
      <div ref={ref} className="geomap" />
      <div className="geomaphint">
        {points.length} point(s) · clic sur un repère pour le détail ·{" "}
        {online ? (
          "fond de carte OpenStreetMap chargé en ligne"
        ) : (
          <button className="btn small" onClick={onOnline}>
            Charger le fond de carte (envoie la zone affichée à OpenStreetMap)
          </button>
        )}
      </div>
    </div>
  );
}

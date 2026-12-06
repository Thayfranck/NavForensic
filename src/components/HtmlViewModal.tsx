import type { HtmlItem } from "../api";
import { Modal } from "./Modal";

/** Code source d'une page HTML en cache, en lecture seule (jamais rendue). */
export function HtmlViewModal({ page, onClose }: { page: HtmlItem; onClose: () => void }) {
  return (
    <Modal wide onClose={onClose}>
        <h3>
          {page.title || page.name}{" "}
          <span className="count">({(page.size / 1024).toFixed(0)} Ko)</span>
        </h3>
        <div className="note">
          Code source brut, affiché en lecture seule : aucun script n'est exécuté et la page n'est pas rendue.
        </div>
        <div className="k">Ressources liées ({page.resources.length})</div>
        <div className="htmlres">
          <table className="helptab">
            <thead>
              <tr><th>Type</th><th>URL</th></tr>
            </thead>
            <tbody>
              {page.resources.map((r, i) => (
                <tr key={i}>
                  <td>{r.kind}</td>
                  <td className="mono">{r.url}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
        <div className="k">Code source</div>
        <pre className="htmlsrc">{page.source}</pre>
        <button className="btn" onClick={() => onClose()}>Fermer</button>
    </Modal>
  );
}

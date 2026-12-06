import { useState } from "react";
import type { KwItem } from "../api";
import { DEFAULT_KW_LISTS, type KwList } from "../model";
import { Modal } from "./Modal";

/** Édition des listes de mots-clés et lancement de la recherche. */
export function KeywordModal({
  lists,
  setLists,
  onSearch,
  onClose,
}: {
  lists: KwList[];
  setLists: (l: KwList[]) => void;
  onSearch: (items: KwItem[]) => void;
  onClose: () => void;
}) {
  const [sel, setSel] = useState(0);
  return (
    <Modal wide onClose={onClose}>
        <h3>Listes de mots-clés forensiques</h3>
        <div className="kwwrap">
          <div className="kwlists">
            {lists.map((l, i) => (
              <div
                key={i}
                className={"kwlistitem" + (i === sel ? " sel" : "")}
                onClick={() => setSel(i)}
              >
                {l.name} <span className="count">({l.words.length})</span>
              </div>
            ))}
            <div className="tagbtns" style={{ marginTop: 6 }}>
              <button
                className="btn"
                onClick={() => {
                  setLists([...lists, { name: "Nouvelle liste", words: [] }]);
                  setSel(lists.length);
                }}
              >
                ＋ Liste
              </button>
              <button
                className="btn"
                onClick={() => setLists(DEFAULT_KW_LISTS)}
                title="Réinitialiser aux listes par défaut"
              >
                ↺ Défaut
              </button>
            </div>
          </div>
          <div className="kwedit">
            {lists[sel] && (
              <>
                <input
                  type="text"
                  value={lists[sel].name}
                  onChange={(e) =>
                    setLists(lists.map((l, i) => (i === sel ? { ...l, name: e.target.value } : l)))
                  }
                  placeholder="Nom de la liste"
                />
                <textarea
                  rows={10}
                  value={lists[sel].words.join("\n")}
                  onChange={(e) =>
                    setLists(
                      lists.map((l, i) =>
                        i === sel ? { ...l, words: e.target.value.split("\n") } : l
                      )
                    )
                  }
                  placeholder="un mot-clé par ligne…"
                />
                <div className="tagbtns">
                  <button
                    className="btn"
                    onClick={() =>
                      onSearch(
                        lists[sel].words
                          .map((w) => w.trim())
                          .filter(Boolean)
                          .map((w) => ({ word: w, list: lists[sel].name }))
                      )
                    }
                  >
                    🔑 Rechercher cette liste
                  </button>
                  <button
                    className="btn"
                    onClick={() =>
                      onSearch(
                        lists.flatMap((l) =>
                          l.words.map((w) => w.trim()).filter(Boolean).map((w) => ({ word: w, list: l.name }))
                        )
                      )
                    }
                  >
                    🔎 Toutes les listes
                  </button>
                  <button
                    className="btn"
                    onClick={() => {
                      const next = lists.filter((_, i) => i !== sel);
                      setLists(next.length ? next : DEFAULT_KW_LISTS);
                      setSel(0);
                    }}
                  >
                    🗑 Supprimer la liste
                  </button>
                </div>
              </>
            )}
          </div>
        </div>
        <button className="btn" onClick={() => onClose()}>Fermer</button>
    </Modal>
  );
}

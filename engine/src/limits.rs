//! Limites rencontrées : tout ce que l'outil n'a pas pu lire, ou a lu en partie.
//!
//! Réunit les notes des artefacts et les limites relevées par l'application
//! (erreurs de chargement, profils non déchiffrés, recherches interrompues),
//! pour qu'une absence de résultat ne passe pas pour une absence de trace.

use crate::model::{Artifact, Cell, Row};
use std::collections::HashSet;

pub const LIMITS_COLUMNS: &[&str] = &["Source", "Élément", "Limite"];
pub const NO_LIMIT: &str = "Aucune limite signalée par l'outil.";

/// Notes d'information : rien n'a manqué à la lecture.
pub const NOTE_EMPTY: &str = "Aucune donnee exploitable trouvee.";
pub const NOTE_CARVED_CACHE: &str =
    "Reconstruction par carving : preuve que le contenu a ete charge/mis en cache. A verifier sur la source.";

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Limit {
    pub source: String,
    pub element: String,
    pub text: String,
}

impl Limit {
    pub fn new(source: &str, element: &str, text: &str) -> Limit {
        Limit { source: source.into(), element: element.into(), text: text.into() }
    }

    /// Erreur de chargement « fichier : cause », constat « cause : fichier », ou cause seule.
    pub fn from_error(source: &str, error: &str) -> Limit {
        const CAUSE_FIRST: [&str; 3] = ["Source introuvable", "Empreinte différente", "Base absente au rechargement"];
        match error.split_once(" : ") {
            Some((text, element)) if CAUSE_FIRST.contains(&text) => Limit::new(source, element, text),
            Some((element, text)) => Limit::new(source, element, text),
            None => Limit::new(source, "Chargement", error),
        }
    }
}

/// Lignes de la liste, sans doublon : notes des artefacts, puis `extra`.
pub fn build_limits(arts: &[Artifact], extra: &[Limit]) -> Vec<Row> {
    let notes = arts.iter().flat_map(|a| {
        a.notes
            .iter()
            .filter(|n| ![NOTE_EMPTY, NOTE_CARVED_CACHE].contains(&n.as_str()))
            .map(|n| Limit::new(&a.evidence, &format!("{} — {}", a.browser, a.kind), n))
    });
    let mut seen = HashSet::new();
    notes
        .chain(extra.iter().cloned())
        .filter(|l| seen.insert(l.clone()))
        .map(|l| {
            let mut r = Row::new();
            r.set("Source", Cell::text(l.source));
            r.set("Élément", Cell::text(l.element));
            r.set("Limite", Cell::text(l.text));
            r
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_reprises_sans_doublon_ni_information() {
        let a = Artifact {
            evidence: "S1 / db".into(),
            path: "p".into(),
            sha256: "h".into(),
            browser: "Session".into(),
            kind: "Messages".into(),
            categories: vec![],
            notes: vec!["3 page(s) illisible(s)".into(), NOTE_EMPTY.into(), NOTE_CARVED_CACHE.into()],
        };
        let e = Limit::from_error("S1", "History : base verrouillée : code 5");
        assert_eq!(e, Limit::new("S1", "History", "base verrouillée : code 5"));
        assert_eq!(Limit::from_error("S1", "Source introuvable : D:/a.E01"), Limit::new("S1", "D:/a.E01", "Source introuvable"));
        assert_eq!(Limit::from_error("S1", "Aucune URL extraite").element, "Chargement");
        let r = build_limits(&[a], &[e.clone(), e]);
        assert_eq!(r.len(), 2);
        let t = |i: usize, c: &str| r[i].get(c).unwrap().as_search();
        assert_eq!((t(0, "Source"), t(0, "Élément"), t(0, "Limite")), ("S1 / db".into(), "Session — Messages".into(), "3 page(s) illisible(s)".into()));
        assert_eq!(t(1, "Élément"), "History");
    }
}

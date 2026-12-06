//! Annulation d'un chargement long, demandée depuis l'interface.
//! Les boucles longues (extraction d'image, parcours, analyse des bases)
//! consultent `requested()` et s'arrêtent au prochain élément.

use std::sync::atomic::{AtomicBool, Ordering};

static FLAG: AtomicBool = AtomicBool::new(false);

pub const MSG: &str = "Chargement annulé par l'utilisateur.";

pub fn request() {
    FLAG.store(true, Ordering::SeqCst);
}
pub fn reset() {
    FLAG.store(false, Ordering::SeqCst);
}
pub fn requested() -> bool {
    FLAG.load(Ordering::SeqCst)
}

//! Déchiffrement des secrets Chromium (mots de passe, cookies) sur le poste
//! d'analyse, avec le compte Windows courant.
//!
//! Chrome / Edge / Brave… chiffrent chaque valeur ainsi :
//!   - entrées récentes (préfixe `v10` / `v11`) : AES-256-GCM. La clé AES est
//!     dans `Local State` (`os_crypt.encrypted_key`), elle-même protégée par
//!     DPAPI (préfixe « DPAPI ») ;
//!   - entrées anciennes (pas de préfixe texte, blob DPAPI brut) : DPAPI direct ;
//!   - entrées récentes `v20` (« app-bound », Chrome 127+) : la clé est liée à
//!     un service COM tournant en SYSTEM, non déchiffrable ici.
//!
//! DPAPI ne rend la clé qu'au compte Windows qui l'a créée : le déchiffrement
//! ne réussit donc que « en direct », sur le poste et le profil d'origine. Sur
//! une image (copie extraite), `CryptUnprotectData` échoue et la valeur reste
//! chiffrée — comportement voulu, aucune configuration.

use std::path::Path;

/// Vrai si la valeur est chiffrée en « app-bound » (préfixe `v20`, Chrome / Edge ≥ 127) :
/// la clé est liée au service d'élévation du navigateur, non déchiffrable ici ni depuis une image.
pub fn is_app_bound(blob: &[u8]) -> bool {
    blob.len() >= 3 && &blob[..3] == b"v20"
}

/// Vrai si le profil active le chiffrement app-bound (clé présente dans `Local State`),
/// même sans identifiant enregistré. Lu sans déchiffrer quoi que ce soit.
pub fn app_bound_active(local_state: &Path) -> bool {
    std::fs::read(local_state)
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .map(|v| v["os_crypt"]["app_bound_encrypted_key"].is_string())
        .unwrap_or(false)
}

/// Clé AES-256 d'un profil, lue dans `Local State` (déchiffrée par DPAPI).
/// `None` si le fichier manque, n'est pas lisible, ou si DPAPI refuse (autre
/// compte Windows, p. ex. une image montée ailleurs).
pub fn master_key(local_state: &Path) -> Option<Vec<u8>> {
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(local_state).ok()?).ok()?;
    let b64 = v["os_crypt"]["encrypted_key"].as_str()?;
    let blob = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, b64).ok()?;
    let dpapi = blob.strip_prefix(b"DPAPI")?;
    let key = dpapi_decrypt(dpapi)?;
    (key.len() == 32).then_some(key)
}

/// Déchiffre une valeur (`password_value`, `encrypted_value`…). `key` est la clé
/// AES du profil (voir [`master_key`]). Renvoie `None` si la valeur n'est pas
/// déchiffrable ici (format `v20`, DPAPI d'un autre compte, clé absente).
pub fn decrypt_value(blob: &[u8], key: Option<&[u8]>) -> Option<String> {
    if blob.is_empty() {
        return None;
    }
    match &blob[..blob.len().min(3)] {
        b"v10" | b"v11" => {
            // 3 octets de préfixe, 12 de nonce, puis chiffré ‖ tag GCM (16).
            let key = key?;
            let (nonce, ct) = blob.get(3..)?.split_at_checked(12)?;
            aes_gcm_decrypt(key, nonce, ct).and_then(|p| String::from_utf8(p).ok())
        }
        // « v20 » : app-bound, hors de portée ici.
        b"v20" => None,
        // Ancien format : la valeur entière est un blob DPAPI.
        _ => dpapi_decrypt(blob).and_then(|p| String::from_utf8(p).ok()),
    }
}

/// AES-256-GCM (nonce 12 o, tag 16 o en fin de `ct`), vérification du tag incluse.
fn aes_gcm_decrypt(key: &[u8], nonce: &[u8], ct: &[u8]) -> Option<Vec<u8>> {
    use aes_gcm::aead::{Aead, KeyInit};
    use aes_gcm::{Aes256Gcm, Key, Nonce};
    if key.len() != 32 || nonce.len() != 12 {
        return None;
    }
    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(key));
    cipher.decrypt(Nonce::from_slice(nonce), ct).ok()
}

/// Déchiffrement DPAPI avec le compte Windows courant. `None` hors Windows ou si
/// `CryptUnprotectData` échoue (blob d'un autre utilisateur ou corrompu).
#[cfg(windows)]
pub fn dpapi_decrypt(blob: &[u8]) -> Option<Vec<u8>> {
    #[repr(C)]
    struct DataBlob {
        cb: u32,
        pb: *mut u8,
    }
    #[link(name = "crypt32")]
    extern "system" {
        fn CryptUnprotectData(
            data_in: *const DataBlob,
            descr: *mut *mut u16,
            entropy: *const DataBlob,
            reserved: *mut core::ffi::c_void,
            prompt: *mut core::ffi::c_void,
            flags: u32,
            data_out: *mut DataBlob,
        ) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn LocalFree(mem: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
    }
    // CryptUnprotectData ne modifie pas l'entrée ; le cast mut est sans risque.
    let mut input = DataBlob { cb: blob.len() as u32, pb: blob.as_ptr() as *mut u8 };
    let mut out = DataBlob { cb: 0, pb: std::ptr::null_mut() };
    // SAFETY : pointeurs valides pour la durée de l'appel ; sortie libérée par LocalFree.
    unsafe {
        if CryptUnprotectData(&mut input, std::ptr::null_mut(), std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), 0, &mut out) == 0 {
            return None;
        }
        let data = std::slice::from_raw_parts(out.pb, out.cb as usize).to_vec();
        LocalFree(out.pb as *mut core::ffi::c_void);
        Some(data)
    }
}

#[cfg(not(windows))]
pub fn dpapi_decrypt(_blob: &[u8]) -> Option<Vec<u8>> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detection_app_bound() {
        assert!(is_app_bound(b"v20abcd"));
        assert!(!is_app_bound(b"v10abcd"));
        assert!(!is_app_bound(b"v2"));
        let t = tempfile::tempdir().unwrap();
        let ls = t.path().join("Local State");
        std::fs::write(&ls, br#"{"os_crypt":{"app_bound_encrypted_key":"QVBQQ...","encrypted_key":"x"}}"#).unwrap();
        assert!(app_bound_active(&ls));
        std::fs::write(&ls, br#"{"os_crypt":{"encrypted_key":"x"}}"#).unwrap();
        assert!(!app_bound_active(&ls));
        assert!(!app_bound_active(&t.path().join("absent")));
    }

    #[test]
    fn v20_et_vide_non_dechiffres() {
        assert_eq!(decrypt_value(b"", None), None);
        assert_eq!(decrypt_value(b"v20abcdef", Some(&[0u8; 32])), None);
        // v10 sans clé : pas de déchiffrement.
        assert_eq!(decrypt_value(b"v10anything", None), None);
    }

    #[test]
    fn aes_gcm_round_trip() {
        use aes_gcm::aead::{Aead, KeyInit};
        use aes_gcm::{Aes256Gcm, Key, Nonce};
        let key = [7u8; 32];
        let nonce = [9u8; 12];
        let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&key));
        let ct = cipher.encrypt(Nonce::from_slice(&nonce), b"motdepasse".as_ref()).unwrap();
        // Reconstitue un blob Chromium « v10 ».
        let mut blob = b"v10".to_vec();
        blob.extend_from_slice(&nonce);
        blob.extend_from_slice(&ct);
        assert_eq!(decrypt_value(&blob, Some(&key)).as_deref(), Some("motdepasse"));
        // Mauvaise clé : le tag GCM ne valide pas.
        assert_eq!(decrypt_value(&blob, Some(&[0u8; 32])), None);
    }
}

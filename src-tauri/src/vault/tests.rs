use std::sync::atomic::{AtomicU32, Ordering};

use super::*;
use crate::storage::{AuthMethod, SettingsPatch, sample};

const PASSWORD: &str = "un mot de passe maître";

fn secret(text: &str) -> Secret {
    Secret::new(text)
}

fn vault() -> Vault {
    let vault = Vault::new(Arc::new(Database::in_memory().unwrap()), || {});
    vault.create(&secret(PASSWORD)).unwrap();
    vault
}

fn draft(name: &str, value: &str) -> SecretDraft {
    SecretDraft {
        name: name.into(),
        category: SecretCategory::SshPassword,
        username: Some("deploy".into()),
        content: Some(SecretContent::of(secret(value))),
    }
}

/// Fait comme si la dernière action datait de `minutes`.
fn wait(vault: &Vault, minutes: u64) {
    let ago = Duration::from_secs(minutes * 60);
    lock(&vault.open).as_mut().unwrap().used.1 = SystemTime::now() - ago;
}

#[test]
fn le_coffre_ne_s_ouvre_qu_avec_son_mot_de_passe() {
    let vault = vault();
    let id = vault.save(None, draft("web", "s3cret")).unwrap();
    vault.lock();
    assert!(!vault.status().unwrap().unlocked);
    assert_eq!(vault.content(&id, None).unwrap_err().code, ErrorCode::VaultLocked);
    assert_eq!(vault.save(None, draft("x", "y")).unwrap_err().code, ErrorCode::VaultLocked);
    assert_eq!(vault.delete(&id).unwrap_err().code, ErrorCode::VaultLocked);
    assert_eq!(vault.unlock(&secret("un autre mot de passe")).unwrap_err().code, ErrorCode::VaultPassword);
    vault.unlock(&secret(PASSWORD)).unwrap();
    assert_eq!(vault.content(&id, None).unwrap().value.expose(), "s3cret");
    assert!(vault.create(&secret(PASSWORD)).is_err());
}

#[test]
fn un_mot_de_passe_maitre_court_est_refuse() {
    let vault = Vault::new(Arc::new(Database::in_memory().unwrap()), || {});
    assert!(vault.create(&secret("trop court")).is_err());
    assert!(!vault.status().unwrap().exists);
}

#[test]
fn rien_ne_sort_en_clair_dans_le_fichier_de_la_base() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("vortex.db");
    let vault = Vault::new(Arc::new(Database::open(&path).unwrap()), || {});
    vault.create(&secret(PASSWORD)).unwrap();
    let mut content = SecretContent::of(secret("VALEUR-TEMOIN"));
    content.notes = Some(secret("NOTE-TEMOIN"));
    let id = vault.save(None, SecretDraft { content: Some(content), ..draft("web", "") }).unwrap();
    vault.save(Some(&id), draft("web", "SECONDE-TEMOIN")).unwrap();
    vault.delete(&vault.save(None, draft("bref", "EFFACE-TEMOIN")).unwrap()).unwrap();
    let mut files = 0;
    for file in std::fs::read_dir(dir.path()).unwrap() {
        let bytes = std::fs::read(file.unwrap().path()).unwrap();
        files += 1;
        for hidden in ["TEMOIN", PASSWORD] {
            assert!(!bytes.windows(hidden.len()).any(|part| part == hidden.as_bytes()));
        }
    }
    assert!(files >= 1);
}

#[test]
fn echanger_deux_contenus_dans_la_base_est_detecte() {
    let vault = vault();
    let first = vault.save(None, draft("a", "1")).unwrap();
    vault.save(None, draft("b", "2")).unwrap();
    vault
        .database
        .lock()
        .unwrap()
        .execute(
            "UPDATE secret_version SET sealed = (SELECT sealed FROM secret_version WHERE secret_id <> ?1)
             WHERE secret_id = ?1",
            [&first],
        )
        .unwrap();
    assert_eq!(vault.content(&first, None).unwrap_err().code, ErrorCode::VaultDamaged);
}

#[test]
fn l_inactivite_verrouille_et_l_activite_repousse() {
    let calls = Arc::new(AtomicU32::new(0));
    let count = calls.clone();
    let vault = Vault::new(Arc::new(Database::in_memory().unwrap()), move || {
        count.fetch_add(1, Ordering::Relaxed);
    });
    vault.create(&secret(PASSWORD)).unwrap();
    wait(&vault, 9);
    vault.touch();
    wait(&vault, 9);
    vault.lock_if_idle();
    assert!(vault.status().unwrap().unlocked);
    wait(&vault, 11);
    // Trop tard : une action après le délai ne garde pas le coffre ouvert.
    let before = calls.load(Ordering::Relaxed);
    vault.touch();
    assert!(!vault.status().unwrap().unlocked);
    assert_eq!(calls.load(Ordering::Relaxed), before + 1);

    vault.unlock(&secret(PASSWORD)).unwrap();
    vault
        .database
        .update_settings(&SettingsPatch { vault_lock_minutes: Some(1), ..Default::default() })
        .unwrap();
    wait(&vault, 2);
    assert!(!vault.status().unwrap().unlocked);
}

#[test]
fn changer_de_mot_de_passe_maitre_garde_les_secrets() {
    let vault = vault();
    let id = vault.save(None, draft("web", "s3cret")).unwrap();
    let new = secret("un tout nouveau mot de passe");
    assert!(vault.change_password(&secret("faux mot de passe"), &new).is_err());
    vault.change_password(&secret(PASSWORD), &new).unwrap();
    vault.lock();
    assert!(vault.unlock(&secret(PASSWORD)).is_err());
    vault.unlock(&new).unwrap();
    assert_eq!(vault.content(&id, None).unwrap().value.expose(), "s3cret");
}

#[test]
fn la_cle_de_secours_ouvre_et_change_le_mot_de_passe() {
    let vault = vault();
    let id = vault.save(None, draft("web", "s3cret")).unwrap();
    let new = secret("un tout nouveau mot de passe");
    assert!(vault.recover(&secret("AAAA"), &new).is_err());
    let old = vault.create_recovery(&secret(PASSWORD)).unwrap();
    let code = vault.create_recovery(&secret(PASSWORD)).unwrap();
    assert_eq!(code.expose().len(), 39);
    vault.lock();
    assert_eq!(vault.recover(&old, &new).unwrap_err().code, ErrorCode::VaultPassword);
    // Recopiée à la main, sans tirets et en minuscules.
    let typed = code.expose().replace('-', " ").to_lowercase().replace('o', "0");
    vault.recover(&secret(&typed), &new).unwrap();
    assert_eq!(vault.content(&id, None).unwrap().value.expose(), "s3cret");
    vault.lock();
    vault.unlock(&new).unwrap();
}

#[test]
fn l_historique_garde_les_dix_derniers_contenus() {
    let vault = vault();
    let id = vault.save(None, draft("web", "0")).unwrap();
    for value in 1..=12 {
        vault.save(Some(&id), draft("web", &value.to_string())).unwrap();
    }
    // Ni un simple changement de nom, ni la même valeur n'ajoutent de version.
    vault.save(Some(&id), draft("web", "12")).unwrap();
    vault.save(Some(&id), SecretDraft { content: None, ..draft("serveur", "") }).unwrap();
    let entry = vault.database.secrets().unwrap().remove(0);
    assert_eq!((entry.name.as_str(), entry.versions.len()), ("serveur", 10));
    let read = |index: usize| vault.content(&id, Some(&entry.versions[index].id)).unwrap();
    assert_eq!((read(0).value.expose(), read(9).value.expose()), ("12", "3"));
}

#[test]
fn supprimer_un_secret_libere_ses_connexions() {
    let vault = vault();
    let id = vault.save(None, draft("web", "s3cret")).unwrap();
    let mut server = sample("web", "a");
    server.auth_method = AuthMethod::Password;
    server.login_secret_id = Some(id.clone());
    server.sudo_secret_id = Some(id.clone());
    vault.database.save_connection(None, server.clone()).unwrap();
    vault.database.save_connection(None, server.clone()).unwrap();
    vault.delete(&id).unwrap();
    for connection in vault.database.library().unwrap().connections {
        assert_eq!((connection.draft.login_secret_id, connection.draft.sudo_secret_id), (None, None));
    }
    assert!(vault.database.secrets().unwrap().is_empty());
    assert_eq!(vault.content(&id, None).unwrap_err().code, ErrorCode::NotFound);
    assert!(vault.database.save_connection(None, server).is_err());
}

#[test]
fn un_export_se_relit_avec_son_mot_de_passe_seulement() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("coffre.json");
    let source = vault();
    source.save(None, draft("web", "VALEUR-TEMOIN")).unwrap();
    source.save(None, draft("base", "autre")).unwrap();
    let password = secret("mot de passe du fichier");
    assert_eq!(write_archive(&source, &path, &password).unwrap(), 2);
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.contains("TEMOIN") && !text.contains("web"));

    let target = vault();
    target.save(None, draft("web", "VALEUR-TEMOIN")).unwrap();
    assert_eq!(read_archive(&target, &path, &secret(PASSWORD)).unwrap_err().code, ErrorCode::VaultPassword);
    assert_eq!(read_archive(&target, &path, &password).unwrap(), 1);
    assert_eq!(read_archive(&target, &path, &password).unwrap(), 0);
    let entries = target.database.secrets().unwrap();
    assert_eq!(entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["base", "web"]);
    std::fs::write(&path, "{}").unwrap();
    assert!(read_archive(&target, &path, &password).is_err());
}

#[test]
fn une_cle_ssh_est_verifiee_et_sa_cle_publique_retenue() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cle");
    let made = std::process::Command::new("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-C", "", "-N", "ouvre-toi", "-f"])
        .arg(&path)
        .status();
    if !made.is_ok_and(|status| status.success()) {
        return;
    }
    let text = std::fs::read_to_string(&path).unwrap();
    let key = |value: &str, passphrase: Option<&str>| SecretDraft {
        category: SecretCategory::SshKey,
        content: Some(SecretContent {
            passphrase: passphrase.map(secret),
            ..SecretContent::of(secret(value))
        }),
        ..draft("clé", "")
    };
    let vault = vault();
    assert!(vault.save(None, key("pas une clé", None)).is_err());
    assert!(vault.save(None, key(&text, Some("fausse"))).is_err());
    let id = vault.save(None, key(&text, None)).unwrap();
    let public = std::fs::read_to_string(path.with_extension("pub")).unwrap();
    let entry = vault.database.secrets().unwrap().remove(0);
    assert_eq!(entry.public_key.as_deref(), Some(public.trim()));
    // La phrase saisie à la connexion rejoint la clé, sans la remplacer.
    let phrase = secret("ouvre-toi");
    let kept = Kept { name: "", category: SecretCategory::Passphrase, username: None, value: &phrase };
    vault.keep(Some(&id), kept).unwrap();
    let content = vault.content(&id, None).unwrap();
    assert_eq!((content.value.expose(), content.passphrase), (text.as_str(), Some(phrase)));
}

#[test]
fn l_ancienne_cle_et_les_secrets_supprimes_quittent_les_fichiers() {
    let folder = tempfile::tempdir().unwrap();
    let database = Arc::new(Database::open(&folder.path().join("vortex.db")).unwrap());
    let vault = Vault::new(database.clone(), || {});
    vault.create(&secret(PASSWORD)).unwrap();
    let id = vault.save(None, draft("web", "s3cret")).unwrap();
    let old = database.vault_meta().unwrap().unwrap().wrapped_key;
    let sealed = database.sealed(&id, None).unwrap().1;
    let present = |wanted: &[u8]| {
        let files = std::fs::read_dir(folder.path()).unwrap().map(|file| std::fs::read(file.unwrap().path()));
        files.map(Result::unwrap).any(|bytes| bytes.windows(wanted.len()).any(|part| part == wanted))
    };
    assert!(present(&old) && present(&sealed));
    vault.delete(&id).unwrap();
    vault.change_password(&secret(PASSWORD), &secret("un autre mot de passe")).unwrap();
    assert!(!present(&old) && !present(&sealed));
}

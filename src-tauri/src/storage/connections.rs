//! Connexions enregistrées. Aucun champ n'accueille de mot de passe : elles citent un secret du coffre.

use rusqlite::{Connection as Sqlite, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::secrets::check_secret;
use super::validation::{self as check, Text};
use super::{Color, Database, Icon, SessionState, new_id, now, text_enum::text_enum};
use crate::error::{AppError, AppResult};

text_enum! {
    /// Les autres protocoles du schéma seront ajoutés avec leur prise en charge réelle.
    Protocol { Ssh = "ssh", Sftp = "sftp", Ftp = "ftp", Ftps = "ftps", Vnc = "vnc", Rdp = "rdp", Telnet = "telnet", Serial = "serial" }
}

text_enum! {
    AuthMethod { Ask = "ask", Password = "password", Key = "key", Agent = "agent" }
}

text_enum! {
    Encoding {
        Utf8 = "utf-8",
        Latin1 = "iso-8859-1",
        Latin9 = "iso-8859-15",
        Windows1252 = "windows-1252",
    }
}

text_enum! {
    Parity { None = "none", Even = "even", Odd = "odd" }
}

text_enum! {
    FlowControl { None = "none", Software = "software", Hardware = "hardware" }
}

/// Réglages d'une ligne série. L'équipement au bout doit avoir les mêmes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct SerialOptions {
    pub baud_rate: u32,
    pub data_bits: u8,
    pub parity: Parity,
    pub stop_bits: u8,
    pub flow_control: FlowControl,
}

impl Default for SerialOptions {
    fn default() -> Self {
        Self {
            baud_rate: 9600,
            data_bits: 8,
            parity: Parity::None,
            stop_bits: 1,
            flow_control: FlowControl::None,
        }
    }
}

/// Réglages rarement filtrés, gardés en JSON dans la colonne `options`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct ConnectionOptions {
    /// Chemin de la clé privée. Son contenu n'est ni lu ni copié.
    pub key_path: Option<String>,
    pub timeout_seconds: u16,
    pub encoding: Encoding,
    pub startup_command: Option<String>,
    /// Ne pas passer par le bastion du dossier.
    pub direct: bool,
    /// Accepter aussi les algorithmes anciens et faibles, pour du matériel qui n'offre rien d'autre.
    pub legacy_algorithms: bool,
    /// Utile au seul protocole série.
    pub serial: SerialOptions,
}

impl Default for ConnectionOptions {
    fn default() -> Self {
        Self {
            key_path: None,
            timeout_seconds: 15,
            encoding: Encoding::Utf8,
            startup_command: None,
            direct: false,
            legacy_algorithms: false,
            serial: SerialOptions::default(),
        }
    }
}

impl Protocol {
    pub fn is_ssh(self) -> bool {
        matches!(self, Self::Ssh | Self::Sftp)
    }

    /// FTP en clair, ou protégé par TLS.
    pub fn is_ftp(self) -> bool {
        matches!(self, Self::Ftp | Self::Ftps)
    }

    pub fn has_files(self) -> bool {
        self.is_ssh() || self.is_ftp()
    }

    /// Écran distant, dans une fenêtre de Vortex.
    pub fn has_screen(self) -> bool {
        matches!(self, Self::Vnc | Self::Rdp)
    }

    pub fn has_terminal(self) -> bool {
        matches!(self, Self::Ssh | Self::Telnet | Self::Serial)
    }
}

/// Champs modifiables d'une connexion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct ConnectionDraft {
    pub name: String,
    pub folder_id: Option<String>,
    pub protocol: Protocol,
    /// Pour une ligne série, nom du port de cet ordinateur : `/dev/cu.usbserial` ou `COM3`.
    pub host: String,
    /// 0 pour une ligne série.
    pub port: u16,
    pub username: Option<String>,
    pub auth_method: AuthMethod,
    pub jump_connection_id: Option<String>,
    /// Secret du coffre qui répond au serveur : mot de passe, clé privée ou phrase secrète d'une clé.
    #[serde(default)]
    pub login_secret_id: Option<String>,
    /// Secret proposé quand `sudo` demande un mot de passe. Jamais envoyé sans un geste.
    #[serde(default)]
    pub sudo_secret_id: Option<String>,
    pub options: ConnectionOptions,
    pub tags: Vec<String>,
    pub description: Option<String>,
    pub color: Option<Color>,
    pub icon: Option<Icon>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LastSession {
    pub started_at: String,
    pub state: SessionState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Connection {
    pub id: String,
    pub favorite: bool,
    pub last_session: Option<LastSession>,
    #[serde(flatten)]
    pub draft: ConnectionDraft,
}

impl ConnectionDraft {
    /// Retire les espaces superflus et refuse toute valeur ambiguë ou dangereuse.
    pub fn normalized(mut self) -> AppResult<Self> {
        self.name = check::required(&self.name, "Le nom", Text::Line(120))?;
        if self.protocol == Protocol::Serial {
            self.host = check::serial_port(&self.host)?;
            check::serial(&self.options.serial)?;
            // Rien de ce qui suit n'a de sens sur un câble.
            (self.port, self.username, self.auth_method) = (0, None, AuthMethod::Ask);
            (self.jump_connection_id, self.options.direct) = (None, false);
        } else {
            self.host = check::host(&self.host)?;
            if self.port == 0 {
                return Err(AppError::invalid("Le port doit être compris entre 1 et 65535."));
            }
        }
        if self.protocol.is_ftp() {
            self.auth_method = AuthMethod::Password;
            // Ses connexions de données ne passent pas par un bastion : le trajet direct est explicite.
            (self.jump_connection_id, self.options.direct) = (None, true);
            (self.sudo_secret_id, self.options.startup_command) = (None, None);
        }
        if self.protocol.has_screen() {
            self.auth_method = AuthMethod::Password;
            (self.sudo_secret_id, self.options.startup_command) = (None, None);
        }
        if self.protocol == Protocol::Telnet {
            // Le serveur pose ses questions dans le terminal.
            (self.auth_method, self.username) = (AuthMethod::Ask, None);
            self.options.startup_command = None;
        }
        self.username = check::username(self.username.as_deref())?;
        self.description = check::optional(self.description.as_deref(), "La description", Text::Block(2000))?;
        self.tags = check::tags(&self.tags)?;
        let options = &mut self.options;
        if !(1..=300).contains(&options.timeout_seconds) {
            return Err(AppError::invalid("Le délai doit être compris entre 1 et 300 secondes."));
        }
        options.key_path =
            check::optional(options.key_path.as_deref(), "Le chemin de la clé", Text::Line(1024))?;
        options.startup_command =
            check::optional(options.startup_command.as_deref(), "La commande", Text::Line(4096))?;
        if self.auth_method != AuthMethod::Key {
            options.key_path = None;
        }
        if !matches!(self.auth_method, AuthMethod::Password | AuthMethod::Key) {
            self.login_secret_id = None;
        }
        if self.jump_connection_id.is_some() {
            options.direct = false;
        }
        Ok(self)
    }
}

impl Database {
    pub fn save_connection(&self, id: Option<&str>, draft: ConnectionDraft) -> AppResult<String> {
        let draft = draft.normalized()?;
        let mut guard = self.lock()?;
        let tx = guard.transaction()?;
        let id = match id {
            Some(id) => {
                update(&tx, id, &draft)?;
                id.to_owned()
            }
            None => insert(&tx, &draft, false)?,
        };
        tx.commit()?;
        Ok(id)
    }

    pub fn duplicate_connection(&self, id: &str) -> AppResult<String> {
        let mut guard = self.lock()?;
        let tx = guard.transaction()?;
        let mut draft = get(&tx, id)?.draft;
        // Coupé par caractères pour rester sous la limite sans casser une lettre accentuée.
        draft.name = format!("{} (copie)", draft.name.chars().take(112).collect::<String>());
        let copy = insert(&tx, &draft, false)?;
        tx.commit()?;
        Ok(copy)
    }

    pub fn move_connections(&self, ids: &[String], folder_id: Option<&str>) -> AppResult<()> {
        self.for_each(ids, |tx, id| {
            require_folder(tx, folder_id)?;
            Ok(tx.execute(
                "UPDATE connection SET folder_id = ?2, updated_at = ?3 WHERE id = ?1 AND deleted_at IS NULL",
                params![id, folder_id, now()],
            )?)
        })
    }

    pub fn set_favorite(&self, ids: &[String], favorite: bool) -> AppResult<()> {
        self.for_each(ids, |tx, id| {
            Ok(tx.execute(
                "UPDATE connection SET favorite = ?2, updated_at = ?3 WHERE id = ?1 AND deleted_at IS NULL",
                params![id, favorite, now()],
            )?)
        })
    }

    /// Sans couleur, une connexion reprend celle de son dossier.
    pub fn set_color(&self, ids: &[String], color: Option<Color>) -> AppResult<()> {
        self.for_each(ids, |tx, id| {
            Ok(tx.execute(
                "UPDATE connection SET color = ?2, updated_at = ?3 WHERE id = ?1 AND deleted_at IS NULL",
                params![id, color, now()],
            )?)
        })
    }

    pub fn delete_connections(&self, ids: &[String]) -> AppResult<()> {
        let mut guard = self.lock()?;
        let tx = guard.transaction()?;
        for id in ids {
            found(delete(&tx, id)?)?;
        }
        refuse_orphans(&tx)?;
        tx.commit()?;
        Ok(())
    }

    /// Tout ou rien : une ligne introuvable annule l'opération entière.
    fn for_each(&self, ids: &[String], change: impl Fn(&Sqlite, &str) -> AppResult<usize>) -> AppResult<()> {
        let mut guard = self.lock()?;
        let tx = guard.transaction()?;
        for id in ids {
            found(change(&tx, id)?)?;
        }
        tx.commit()?;
        Ok(())
    }
}

fn found(changed: usize) -> AppResult<()> {
    if changed == 0 { Err(AppError::missing("Cette connexion n'existe plus.")) } else { Ok(()) }
}

pub(super) fn delete(tx: &Sqlite, id: &str) -> AppResult<usize> {
    Ok(tx.execute(
        "UPDATE connection SET deleted_at = ?2 WHERE id = ?1 AND deleted_at IS NULL",
        params![id, now()],
    )?)
}

/// Un bastion supprimé ferait croire à une connexion directe : la suppression est refusée.
pub(super) fn refuse_orphans(tx: &Sqlite) -> AppResult<()> {
    let orphan: Option<(String, u32)> = tx
        .query_row(
            "SELECT j.name, count(*) FROM connection c JOIN connection j ON j.id = c.jump_connection_id
             WHERE c.deleted_at IS NULL AND j.deleted_at IS NOT NULL GROUP BY j.id LIMIT 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    match orphan {
        None => Ok(()),
        Some((name, count)) => Err(AppError::invalid(format!(
            "« {name} » sert de bastion à {count} autre{s} connexion{s}.",
            s = if count > 1 { "s" } else { "" }
        ))
        .action("Changez d'abord le bastion de ces connexions.")),
    }?;
    let folder: Option<(String, String)> = tx
        .query_row(
            "SELECT j.name, f.name FROM folder f JOIN connection j ON j.id = f.default_jump_id
             WHERE f.deleted_at IS NULL AND j.deleted_at IS NOT NULL LIMIT 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    match folder {
        None => Ok(()),
        Some((name, folder)) => {
            Err(AppError::invalid(format!("« {name} » est le bastion par défaut du dossier « {folder} »."))
                .action("Changez d'abord le bastion de ce dossier."))
        }
    }
}

fn require_folder(tx: &Sqlite, id: Option<&str>) -> AppResult<()> {
    let Some(id) = id else { return Ok(()) };
    let exists: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM folder WHERE id = ?1 AND deleted_at IS NULL)",
        [id],
        |row| row.get(0),
    )?;
    if exists { Ok(()) } else { Err(AppError::missing("Ce dossier n'existe plus.")) }
}

/// Le bastion doit exister et la chaîne des bastions ne doit jamais revenir sur elle-même.
fn check_jump(tx: &Sqlite, id: &str, jump: Option<&str>) -> AppResult<()> {
    let Some(jump) = jump else { return Ok(()) };
    if !get(tx, jump)?.draft.protocol.is_ssh() {
        return Err(AppError::invalid("Un bastion doit être un serveur SSH."));
    }
    let (exists, cycle): (bool, bool) = tx.query_row(
        "WITH RECURSIVE chain(id) AS (
           SELECT id FROM connection WHERE id = ?1 AND deleted_at IS NULL
           UNION
           SELECT c.jump_connection_id FROM connection c JOIN chain ON c.id = chain.id
           WHERE c.jump_connection_id IS NOT NULL
         )
         SELECT count(*) > 0, coalesce(max(id = ?2), 0) FROM chain",
        [jump, id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    if !exists {
        return Err(AppError::missing("Ce bastion n'existe plus."));
    }
    if cycle {
        return Err(AppError::invalid("Ce bastion passe déjà par cette connexion.")
            .action("Choisissez un autre bastion."));
    }
    Ok(())
}

fn options_json(draft: &ConnectionDraft) -> AppResult<String> {
    serde_json::to_string(&draft.options).map_err(|_| AppError::invalid("Les options sont illisibles."))
}

/// `draft` doit déjà être normalisé.
pub(super) fn insert(tx: &Sqlite, draft: &ConnectionDraft, favorite: bool) -> AppResult<String> {
    let id = new_id();
    require_folder(tx, draft.folder_id.as_deref())?;
    check_jump(tx, &id, draft.jump_connection_id.as_deref())?;
    check_secret(tx, draft.login_secret_id.as_deref())?;
    check_secret(tx, draft.sudo_secret_id.as_deref())?;
    tx.execute(
        "INSERT INTO connection (id, folder_id, name, protocol, host, port, username, auth_method,
           jump_connection_id, options, description, color, icon, favorite, created_at, updated_at,
           login_secret_id, sudo_secret_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?15, ?16, ?17)",
        params![
            id,
            draft.folder_id,
            draft.name,
            draft.protocol,
            draft.host,
            (draft.port != 0).then_some(draft.port),
            draft.username,
            draft.auth_method,
            draft.jump_connection_id,
            options_json(draft)?,
            draft.description,
            draft.color,
            draft.icon,
            favorite,
            now(),
            draft.login_secret_id,
            draft.sudo_secret_id,
        ],
    )?;
    set_tags(tx, &id, &draft.tags)?;
    Ok(id)
}

fn update(tx: &Sqlite, id: &str, draft: &ConnectionDraft) -> AppResult<()> {
    require_folder(tx, draft.folder_id.as_deref())?;
    check_jump(tx, id, draft.jump_connection_id.as_deref())?;
    check_secret(tx, draft.login_secret_id.as_deref())?;
    check_secret(tx, draft.sudo_secret_id.as_deref())?;
    let changed = tx.execute(
        "UPDATE connection SET folder_id = ?2, name = ?3, protocol = ?4, host = ?5, port = ?6, username = ?7,
           auth_method = ?8, jump_connection_id = ?9, options = ?10, description = ?11, color = ?12, icon = ?13,
           updated_at = ?14, login_secret_id = ?15, sudo_secret_id = ?16
         WHERE id = ?1 AND deleted_at IS NULL",
        params![
            id,
            draft.folder_id,
            draft.name,
            draft.protocol,
            draft.host,
            (draft.port != 0).then_some(draft.port),
            draft.username,
            draft.auth_method,
            draft.jump_connection_id,
            options_json(draft)?,
            draft.description,
            draft.color,
            draft.icon,
            now(),
            draft.login_secret_id,
            draft.sudo_secret_id,
        ],
    )?;
    found(changed)?;
    set_tags(tx, id, &draft.tags)
}

pub(super) fn set_jump(tx: &Sqlite, id: &str, jump: &str) -> AppResult<()> {
    check_jump(tx, id, Some(jump))?;
    tx.execute("UPDATE connection SET jump_connection_id = ?2 WHERE id = ?1", [id, jump])?;
    Ok(())
}

fn set_tags(tx: &Sqlite, id: &str, tags: &[String]) -> AppResult<()> {
    tx.execute("DELETE FROM connection_tag WHERE connection_id = ?1", [id])?;
    for tag in tags {
        tx.execute(
            "INSERT INTO tag (id, name, updated_at) VALUES (?1, ?2, ?3) ON CONFLICT DO NOTHING",
            params![new_id(), tag, now()],
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO connection_tag (connection_id, tag_id) SELECT ?1, id FROM tag WHERE name = ?2",
            [id, tag],
        )?;
    }
    tx.execute("DELETE FROM tag WHERE id NOT IN (SELECT tag_id FROM connection_tag)", [])?;
    Ok(())
}

pub(super) fn get(tx: &Sqlite, id: &str) -> AppResult<Connection> {
    select(tx, "AND c.id = ?1", [id])?
        .pop()
        .ok_or_else(|| AppError::missing("Cette connexion n'existe plus."))
}

pub(super) fn all(tx: &Sqlite) -> AppResult<Vec<Connection>> {
    select(tx, "", [])
}

fn select(tx: &Sqlite, filter: &str, params: impl rusqlite::Params) -> AppResult<Vec<Connection>> {
    let mut statement = tx.prepare(&format!(
        "WITH last AS (
           SELECT connection_id, started_at, outcome,
                  row_number() OVER (PARTITION BY connection_id ORDER BY started_at DESC, id DESC) AS rank
           FROM session_history
         )
         SELECT c.id, c.favorite, c.name, c.folder_id, c.protocol, c.host, c.port, c.username, c.auth_method,
                c.jump_connection_id, c.options, c.description, c.color, c.icon,
                (SELECT json_group_array(name) FROM (
                   SELECT t.name FROM connection_tag ct JOIN tag t ON t.id = ct.tag_id
                   WHERE ct.connection_id = c.id ORDER BY t.name COLLATE NOCASE)),
                last.started_at, last.outcome, c.login_secret_id, c.sudo_secret_id
         FROM connection c LEFT JOIN last ON last.connection_id = c.id AND last.rank = 1
         WHERE c.deleted_at IS NULL {filter}
         ORDER BY c.name COLLATE NOCASE, c.id"
    ))?;
    let rows = statement
        .query_map(params, |row| {
            let started_at: Option<String> = row.get(15)?;
            Ok(Connection {
                id: row.get(0)?,
                favorite: row.get(1)?,
                last_session: match started_at {
                    None => None,
                    Some(started_at) => {
                        let outcome: Option<String> = row.get(16)?;
                        Some(LastSession {
                            started_at,
                            state: SessionState::from_outcome(outcome.as_deref()),
                        })
                    }
                },
                draft: ConnectionDraft {
                    name: row.get(2)?,
                    folder_id: row.get(3)?,
                    protocol: row.get(4)?,
                    host: row.get(5)?,
                    port: row.get::<_, Option<u16>>(6)?.unwrap_or(0),
                    username: row.get(7)?,
                    auth_method: row.get(8)?,
                    jump_connection_id: row.get(9)?,
                    login_secret_id: row.get(17)?,
                    sudo_secret_id: row.get(18)?,
                    options: json(row, 10)?,
                    description: row.get(11)?,
                    color: row.get(12)?,
                    icon: row.get(13)?,
                    tags: json(row, 14)?,
                },
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(rows)
}

pub(super) fn json<T: serde::de::DeserializeOwned>(
    row: &rusqlite::Row<'_>,
    column: usize,
) -> rusqlite::Result<T> {
    let text: String = row.get(column)?;
    serde_json::from_str(&text).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(column, rusqlite::types::Type::Text, Box::new(error))
    })
}

#[cfg(test)]
pub(crate) fn sample(name: &str, host: &str) -> ConnectionDraft {
    ConnectionDraft {
        name: name.into(),
        folder_id: None,
        protocol: Protocol::Ssh,
        host: host.into(),
        port: 22,
        username: Some("admin".into()),
        auth_method: AuthMethod::Ask,
        jump_connection_id: None,
        login_secret_id: None,
        sudo_secret_id: None,
        options: ConnectionOptions::default(),
        tags: vec![],
        description: None,
        color: None,
        icon: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorCode;

    fn connections(db: &Database) -> Vec<Connection> {
        db.library().unwrap().connections
    }

    #[test]
    fn une_connexion_se_cree_se_relit_et_se_modifie_sans_perte() {
        let db = Database::in_memory().unwrap();
        let mut draft = sample(" web-01 ", " web.example.org ");
        draft.tags = vec!["nginx".into(), "Web".into(), "web".into(), " ".into()];
        draft.auth_method = AuthMethod::Key;
        draft.options.key_path = Some("~/.ssh/id_ed25519".into());
        draft.options.encoding = Encoding::Latin9;
        draft.color = Some(Color::Teal);
        let id = db.save_connection(None, draft).unwrap();
        let saved = connections(&db).remove(0);
        assert_eq!((saved.draft.name.as_str(), saved.draft.host.as_str()), ("web-01", "web.example.org"));
        assert_eq!(saved.draft.tags, ["nginx", "Web"]);
        assert_eq!(saved.draft.options.encoding, Encoding::Latin9);

        let mut change = saved.draft.clone();
        change.port = 2222;
        change.tags = vec!["java".into()];
        db.save_connection(Some(&id), change.clone()).unwrap();
        let read = connections(&db);
        assert_eq!(read.len(), 1);
        assert_eq!(read[0].draft, change);
        let tags: i64 = db.lock().unwrap().query_row("SELECT count(*) FROM tag", [], |r| r.get(0)).unwrap();
        assert_eq!(tags, 1, "les étiquettes inutilisées sont retirées");
    }

    #[test]
    fn la_cle_est_oubliee_quand_la_methode_change() {
        let mut draft = sample("a", "h");
        draft.options.key_path = Some("/cle".into());
        assert_eq!(draft.normalized().unwrap().options.key_path, None);
    }

    #[test]
    fn une_copie_n_est_pas_favorite_et_garde_le_reste() {
        let db = Database::in_memory().unwrap();
        let id = db.save_connection(None, sample(&"é".repeat(120), "h")).unwrap();
        db.set_favorite(std::slice::from_ref(&id), true).unwrap();
        let copy = db.duplicate_connection(&id).unwrap();
        let copy = get(&db.lock().unwrap(), &copy).unwrap();
        assert!(!copy.favorite && copy.draft.name.ends_with(" (copie)"));
        assert_eq!(copy.draft.host, "h");
    }

    #[test]
    fn une_couleur_se_donne_et_se_retire_a_plusieurs_connexions() {
        let db = Database::in_memory().unwrap();
        let ids: Vec<_> =
            ["a", "b"].iter().map(|n| db.save_connection(None, sample(n, n)).unwrap()).collect();
        for color in [Some(Color::Orange), None] {
            db.set_color(&ids, color).unwrap();
            assert!(connections(&db).iter().all(|item| item.draft.color == color));
        }
        assert!(db.set_color(&["absent".into()], None).is_err());
    }

    #[test]
    fn une_operation_groupee_est_annulee_en_entier_si_une_ligne_manque() {
        let db = Database::in_memory().unwrap();
        let id = db.save_connection(None, sample("a", "h")).unwrap();
        let error = db.delete_connections(&[id, "absent".into()]).unwrap_err();
        assert_eq!(error.code, ErrorCode::NotFound);
        assert_eq!(connections(&db).len(), 1);
    }

    #[test]
    fn un_bastion_utilise_ne_se_supprime_pas_seul() {
        let db = Database::in_memory().unwrap();
        let bastion = db.save_connection(None, sample("bastion", "b")).unwrap();
        let mut draft = sample("cible", "c");
        draft.jump_connection_id = Some(bastion.clone());
        let target = db.save_connection(None, draft).unwrap();
        assert!(
            db.delete_connections(std::slice::from_ref(&bastion))
                .unwrap_err()
                .message
                .contains("1 autre connexion.")
        );
        db.delete_connections(&[bastion, target]).unwrap();
        assert!(connections(&db).is_empty());
    }

    #[test]
    fn une_boucle_de_bastions_est_refusee() {
        let db = Database::in_memory().unwrap();
        let a = db.save_connection(None, sample("a", "a")).unwrap();
        let mut b = sample("b", "b");
        b.jump_connection_id = Some(a.clone());
        let b = db.save_connection(None, b).unwrap();
        for jump in [&a, &b] {
            let mut draft = sample("a", "a");
            draft.jump_connection_id = Some(jump.clone());
            assert_eq!(db.save_connection(Some(&a), draft).unwrap_err().code, ErrorCode::InvalidInput);
        }
    }

    #[test]
    fn un_dossier_inconnu_est_refuse() {
        let db = Database::in_memory().unwrap();
        let id = db.save_connection(None, sample("a", "h")).unwrap();
        assert_eq!(db.move_connections(&[id], Some("absent")).unwrap_err().code, ErrorCode::NotFound);
    }

    #[test]
    fn mille_connexions_se_lisent_vite() {
        let db = Database::in_memory().unwrap();
        {
            let mut guard = db.lock().unwrap();
            let tx = guard.transaction().unwrap();
            for i in 0..1000 {
                let mut draft = sample(&format!("srv-{i:04}"), "192.0.2.1");
                draft.tags = vec!["k8s".into(), format!("zone-{}", i % 10)];
                insert(&tx, &draft, false).unwrap();
            }
            tx.commit().unwrap();
        }
        let start = std::time::Instant::now();
        assert_eq!(connections(&db).len(), 1000);
        // Large marge : le test tourne sans optimisation et parfois sur une machine chargée.
        assert!(start.elapsed().as_millis() < 500, "{:?}", start.elapsed());
    }
}

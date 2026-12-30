//! Arborescence des dossiers, sans limite de profondeur.

use std::collections::HashMap;

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::validation::{self as check, Text};
use super::{Database, connections, new_id, now, text_enum::text_enum};
use crate::error::{AppError, AppResult};

text_enum! {
    /// L'environnement porte la couleur de repérage des sessions.
    Environment {
        Production = "production",
        Preproduction = "preproduction",
        Development = "development",
        Personal = "personal",
    }
}

text_enum! {
    /// Couleurs du design system, lisibles dans les deux thèmes.
    Color {
        Red = "red", Orange = "orange", Amber = "amber", Green = "green", Teal = "teal", Blue = "blue",
        Violet = "violet", Pink = "pink", Grey = "grey",
    }
}

text_enum! {
    Icon {
        Server = "server",
        Database = "database",
        Container = "container",
        Cloud = "cloud",
        Network = "network",
        Globe = "globe",
        Shield = "shield",
        Laptop = "laptop",
    }
}

/// Valeurs reprises par les connexions du dossier qui n'ont pas les leurs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
#[ts(export)]
pub struct FolderDefaults {
    pub username: Option<String>,
    pub key_path: Option<String>,
    pub jump_connection_id: Option<String>,
}

/// Valeur en vigueur et dossier qui la définit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Inherited {
    pub value: String,
    pub folder_id: String,
}

/// Ce que reçoit une connexion rangée dans le dossier, tous niveaux compris.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct InheritedDefaults {
    pub username: Option<Inherited>,
    pub key_path: Option<Inherited>,
    pub jump_connection_id: Option<Inherited>,
}

/// `environment` est hérité du dossier parent quand `own_environment` est vide.
/// `connection_count` inclut les sous-dossiers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FolderNode {
    pub id: String,
    pub parent_id: Option<String>,
    pub name: String,
    pub environment: Option<Environment>,
    pub own_environment: Option<Environment>,
    pub color: Option<Color>,
    /// Couleur affichée : la sienne, sinon celle du dossier parent. Vide si l'environnement la donne.
    pub tint: Option<Color>,
    pub icon: Option<Icon>,
    pub depth: u32,
    pub connection_count: u32,
    pub defaults: FolderDefaults,
    pub inherited: InheritedDefaults,
}

#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct FolderDraft {
    pub name: String,
    pub parent_id: Option<String>,
    pub environment: Option<Environment>,
    pub color: Option<Color>,
    pub icon: Option<Icon>,
    #[serde(default)]
    pub defaults: FolderDefaults,
}

impl FolderDraft {
    /// Un dossier suit les mêmes règles de saisie qu'une connexion.
    pub(super) fn normalized(mut self) -> AppResult<Self> {
        self.name = check::required(&self.name, "Le nom du dossier", Text::Line(120))?;
        self.defaults.username = check::username(self.defaults.username.as_deref())?;
        self.defaults.key_path =
            check::optional(self.defaults.key_path.as_deref(), "Le chemin de la clé", Text::Line(1024))?;
        Ok(self)
    }
}

/// Sort du contenu d'un dossier supprimé. Le choix est toujours demandé.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum FolderContents {
    MoveToParent,
    Delete,
}

impl Database {
    pub fn save_folder(&self, id: Option<&str>, draft: FolderDraft) -> AppResult<String> {
        let draft = draft.normalized()?;
        let mut guard = self.lock()?;
        let tx = guard.transaction()?;
        let id = match id {
            None => insert(&tx, &draft)?,
            Some(id) => {
                if parent_of(&tx, id)? != draft.parent_id {
                    place(&tx, id, draft.parent_id.as_deref(), None)?;
                }
                tx.execute(
                    "UPDATE folder SET name = ?2, environment = ?3, color = ?4, icon = ?5, updated_at = ?6
                     WHERE id = ?1",
                    params![id, draft.name, draft.environment, draft.color, draft.icon, now()],
                )?;
                id.to_owned()
            }
        };
        set_defaults(&tx, &id, &draft.defaults)?;
        tx.commit()?;
        Ok(id)
    }

    /// Place le dossier dans `parent_id`, avant `before_id` ou en dernier.
    pub fn move_folder(&self, id: &str, parent_id: Option<&str>, before_id: Option<&str>) -> AppResult<()> {
        let mut guard = self.lock()?;
        let tx = guard.transaction()?;
        parent_of(&tx, id)?;
        place(&tx, id, parent_id, before_id)?;
        tx.commit()?;
        Ok(())
    }

    pub fn delete_folder(&self, id: &str, contents: FolderContents) -> AppResult<()> {
        let mut guard = self.lock()?;
        let tx = guard.transaction()?;
        let parent = parent_of(&tx, id)?;
        match contents {
            FolderContents::MoveToParent => {
                for child in children(&tx, Some(id))? {
                    place(&tx, &child, parent.as_deref(), Some(id))?;
                }
                tx.execute(
                    "UPDATE connection SET folder_id = ?2, updated_at = ?3
                     WHERE folder_id = ?1 AND deleted_at IS NULL",
                    params![id, parent, now()],
                )?;
                tx.execute("UPDATE folder SET deleted_at = ?2 WHERE id = ?1", params![id, now()])?;
            }
            FolderContents::Delete => {
                for folder in subtree(&tx, id)? {
                    let mut statement =
                        tx.prepare("SELECT id FROM connection WHERE folder_id = ?1 AND deleted_at IS NULL")?;
                    let ids: Vec<String> =
                        statement.query_map([&folder], |row| row.get(0))?.collect::<Result<_, _>>()?;
                    for connection in ids {
                        connections::delete(&tx, &connection)?;
                    }
                    tx.execute("UPDATE folder SET deleted_at = ?2 WHERE id = ?1", params![folder, now()])?;
                }
                connections::refuse_orphans(&tx)?;
            }
        }
        tx.commit()?;
        Ok(())
    }
}

pub(super) fn set_defaults(tx: &Connection, id: &str, defaults: &FolderDefaults) -> AppResult<()> {
    if let Some(jump) = &defaults.jump_connection_id {
        connections::get(tx, jump)?;
    }
    tx.execute(
        "UPDATE folder SET default_username = ?2, default_key_path = ?3, default_jump_id = ?4 WHERE id = ?1",
        params![id, defaults.username, defaults.key_path, defaults.jump_connection_id],
    )?;
    Ok(())
}

/// Le brouillon doit déjà être normalisé. Les valeurs par défaut s'ajoutent avec `set_defaults`.
pub(super) fn insert(tx: &Connection, draft: &FolderDraft) -> AppResult<String> {
    if let Some(parent) = &draft.parent_id {
        parent_of(tx, parent)?;
    }
    let id = new_id();
    tx.execute(
        "INSERT INTO folder (id, parent_id, name, environment, color, icon, position, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6,
           (SELECT coalesce(max(position) + 1, 0) FROM folder WHERE parent_id IS ?2 AND deleted_at IS NULL),
           ?7, ?7)",
        params![id, draft.parent_id, draft.name, draft.environment, draft.color, draft.icon, now()],
    )?;
    Ok(id)
}

/// Retourne le parent, ou une erreur si le dossier n'existe plus.
fn parent_of(tx: &Connection, id: &str) -> AppResult<Option<String>> {
    tx.query_row("SELECT parent_id FROM folder WHERE id = ?1 AND deleted_at IS NULL", [id], |row| row.get(0))
        .optional()?
        .ok_or_else(|| AppError::missing("Ce dossier n'existe plus."))
}

fn children(tx: &Connection, parent: Option<&str>) -> AppResult<Vec<String>> {
    let mut statement = tx.prepare(
        "SELECT id FROM folder WHERE parent_id IS ?1 AND deleted_at IS NULL ORDER BY position, id",
    )?;
    Ok(statement.query_map([parent], |row| row.get(0))?.collect::<Result<_, _>>()?)
}

fn subtree(tx: &Connection, id: &str) -> AppResult<Vec<String>> {
    let mut statement = tx.prepare(
        "WITH RECURSIVE sub(id) AS (
           SELECT ?1 UNION ALL
           SELECT f.id FROM folder f JOIN sub ON f.parent_id = sub.id WHERE f.deleted_at IS NULL
         ) SELECT id FROM sub",
    )?;
    Ok(statement.query_map([id], |row| row.get(0))?.collect::<Result<_, _>>()?)
}

fn place(tx: &Connection, id: &str, parent: Option<&str>, before: Option<&str>) -> AppResult<()> {
    if let Some(parent) = parent {
        parent_of(tx, parent)?;
        if subtree(tx, id)?.iter().any(|folder| folder == parent) {
            return Err(AppError::invalid("Un dossier ne peut pas être placé dans lui-même."));
        }
    }
    let mut order = children(tx, parent)?;
    order.retain(|sibling| sibling != id);
    let index = before.and_then(|before| order.iter().position(|s| s == before)).unwrap_or(order.len());
    order.insert(index, id.to_owned());
    tx.execute(
        "UPDATE folder SET parent_id = ?2, updated_at = ?3 WHERE id = ?1",
        params![id, parent, now()],
    )?;
    for (position, sibling) in (0_i64..).zip(&order) {
        tx.execute("UPDATE folder SET position = ?2 WHERE id = ?1", params![sibling, position])?;
    }
    Ok(())
}

/// Dossiers dans l'ordre d'affichage : chaque parent précède ses enfants.
pub(super) fn all(connection: &Connection) -> AppResult<Vec<FolderNode>> {
    let mut statement = connection.prepare(
            "WITH RECURSIVE
               tree(id, parent_id, name, environment, own_environment, color, icon, depth, sort_path) AS (
                 SELECT id, parent_id, name, environment, environment, color, icon, 0,
                        printf('%08d%s', position, id)
                 FROM folder WHERE parent_id IS NULL AND deleted_at IS NULL
                 UNION ALL
                 SELECT f.id, f.parent_id, f.name, coalesce(f.environment, t.environment),
                        f.environment, f.color, f.icon, t.depth + 1,
                        t.sort_path || '/' || printf('%08d%s', f.position, f.id)
                 FROM folder f JOIN tree t ON f.parent_id = t.id
                 WHERE f.deleted_at IS NULL
               ),
               closure(ancestor, descendant) AS (
                 SELECT id, id FROM tree
                 UNION ALL
                 SELECT c.ancestor, t.id FROM tree t JOIN closure c ON t.parent_id = c.descendant
               ),
               totals(id, total) AS (
                 SELECT cl.ancestor, count(*)
                 FROM closure cl JOIN connection c ON c.folder_id = cl.descendant
                 WHERE c.deleted_at IS NULL GROUP BY cl.ancestor
               )
             SELECT tree.id, parent_id, name, environment, own_environment, color, icon, depth, coalesce(total, 0),
                    (SELECT json_array(default_username, default_key_path, default_jump_id)
                     FROM folder f WHERE f.id = tree.id)
             FROM tree LEFT JOIN totals ON totals.id = tree.id
             ORDER BY sort_path",
        )?;
    let mut folders: Vec<FolderNode> = statement
        .query_map([], |row| {
            let (username, key_path, jump_connection_id) = connections::json(row, 9)?;
            Ok(FolderNode {
                id: row.get(0)?,
                parent_id: row.get(1)?,
                name: row.get(2)?,
                environment: row.get(3)?,
                own_environment: row.get(4)?,
                color: row.get(5)?,
                tint: None,
                icon: row.get(6)?,
                depth: row.get(7)?,
                connection_count: row.get(8)?,
                defaults: FolderDefaults { username, key_path, jump_connection_id },
                inherited: InheritedDefaults::default(),
            })
        })?
        .collect::<Result<_, _>>()?;
    let mut known: HashMap<String, InheritedDefaults> = HashMap::new();
    let mut tints: HashMap<String, Color> = HashMap::new();
    for folder in &mut folders {
        let above =
            folder.parent_id.as_ref().and_then(|parent| known.get(parent)).cloned().unwrap_or_default();
        let nearest = |own: &Option<String>, above: Option<Inherited>| {
            own.clone().map(|value| Inherited { value, folder_id: folder.id.clone() }).or(above)
        };
        folder.inherited = InheritedDefaults {
            username: nearest(&folder.defaults.username, above.username),
            key_path: nearest(&folder.defaults.key_path, above.key_path),
            jump_connection_id: nearest(&folder.defaults.jump_connection_id, above.jump_connection_id),
        };
        known.insert(folder.id.clone(), folder.inherited.clone());
        // Un environnement choisi ici dit plus qu'une couleur choisie au-dessus.
        let above = folder.parent_id.as_ref().filter(|_| folder.own_environment.is_none());
        folder.tint = folder.color.or_else(|| above.and_then(|parent| tints.get(parent)).copied());
        if let Some(tint) = folder.tint {
            tints.insert(folder.id.clone(), tint);
        }
    }
    Ok(folders)
}

#[cfg(test)]
mod tests {
    use super::*;

    const D: &str = "'2026-01-01','2026-01-01'";

    #[test]
    fn l_arborescence_garde_l_ordre_les_totaux_et_l_environnement_herite() {
        let db = Database::in_memory().unwrap();
        db.lock()
            .unwrap()
            .execute_batch(&format!(
                "INSERT INTO folder (id,parent_id,name,environment,position,created_at,updated_at) VALUES
                   ('p',NULL,'PRODUCTION','production',0,{D}),
                   ('k','p','Kubernetes',NULL,0,{D}),
                   ('b','p','Bases','personal',1,{D}),
                   ('d',NULL,'DEVELOPMENT','development',1,{D});
                 INSERT INTO folder (id,parent_id,name,created_at,updated_at,deleted_at) VALUES
                   ('x','p','Supprimé',{D},'2026-01-02');
                 INSERT INTO connection (id,folder_id,name,protocol,host,created_at,updated_at) VALUES
                   ('1','k','m1','ssh','h',{D}),('2','k','m2','ssh','h',{D}),('3','p','w','ssh','h',{D});
                 INSERT INTO connection (id,folder_id,name,protocol,host,created_at,updated_at,deleted_at) VALUES
                   ('4','k','ancien','ssh','h',{D},'2026-01-02');"
            ))
            .unwrap();
        let folders = db.library().unwrap().folders;
        let view: Vec<_> =
            folders.iter().map(|f| (f.id.as_str(), f.depth, f.connection_count, f.environment)).collect();
        assert_eq!(
            view,
            [
                ("p", 0, 3, Some(Environment::Production)),
                ("k", 1, 2, Some(Environment::Production)),
                ("b", 1, 0, Some(Environment::Personal)),
                ("d", 0, 0, Some(Environment::Development)),
            ]
        );
    }

    #[test]
    fn une_arborescence_profonde_est_lue_en_entier() {
        let db = Database::in_memory().unwrap();
        {
            let connection = db.lock().unwrap();
            for i in 0..60 {
                let parent = if i == 0 { "NULL".into() } else { format!("'f{}'", i - 1) };
                connection
                    .execute_batch(&format!(
                        "INSERT INTO folder (id,parent_id,name,created_at,updated_at) VALUES ('f{i}',{parent},'n',{D})"
                    ))
                    .unwrap();
            }
        }
        let folders = db.library().unwrap().folders;
        assert_eq!(folders.len(), 60);
        assert_eq!(folders[59].depth, 59);
    }

    #[test]
    fn un_sous_dossier_prend_la_couleur_du_dossier_parent() {
        let db = Database::in_memory().unwrap();
        let save = |name: &str, parent: Option<&String>, color, environment| {
            let parent_id = parent.cloned();
            db.save_folder(
                None,
                FolderDraft { name: name.into(), parent_id, color, environment, ..Default::default() },
            )
            .unwrap()
        };
        let top = save("a", None, Some(Color::Blue), None);
        let middle = save("b", Some(&top), None, None);
        save("c", Some(&middle), None, None);
        save("d", Some(&middle), Some(Color::Pink), None);
        save("e", Some(&middle), None, Some(Environment::Production));
        let tints: Vec<_> = db.library().unwrap().folders.iter().map(|f| f.tint).collect();
        assert_eq!(tints, [Some(Color::Blue), Some(Color::Blue), Some(Color::Blue), Some(Color::Pink), None]);
    }

    fn folder(db: &Database, name: &str, parent: Option<&str>) -> String {
        let draft =
            FolderDraft { name: name.into(), parent_id: parent.map(Into::into), ..Default::default() };
        db.save_folder(None, draft).unwrap()
    }

    fn view(db: &Database) -> Vec<(String, u32, u32)> {
        db.library().unwrap().folders.into_iter().map(|f| (f.name, f.depth, f.connection_count)).collect()
    }

    fn row(name: &str, depth: u32, count: u32) -> (String, u32, u32) {
        (name.into(), depth, count)
    }

    #[test]
    fn un_dossier_se_deplace_avant_un_autre_ou_en_dernier() {
        let db = Database::in_memory().unwrap();
        let (a, b, c) = (folder(&db, "a", None), folder(&db, "b", None), folder(&db, "c", None));
        db.move_folder(&c, None, Some(&a)).unwrap();
        assert_eq!(view(&db), [row("c", 0, 0), row("a", 0, 0), row("b", 0, 0)]);
        db.move_folder(&c, Some(&b), None).unwrap();
        assert_eq!(view(&db), [row("a", 0, 0), row("b", 0, 0), row("c", 1, 0)]);
    }

    #[test]
    fn une_boucle_de_dossiers_est_refusee() {
        let db = Database::in_memory().unwrap();
        let a = folder(&db, "a", None);
        let b = folder(&db, "b", Some(&a));
        for target in [&a, &b] {
            assert!(db.move_folder(&a, Some(target), None).is_err());
        }
        assert_eq!(view(&db), [row("a", 0, 0), row("b", 1, 0)]);
    }

    #[test]
    fn supprimer_un_dossier_deplace_ou_supprime_son_contenu() {
        for (contents, expected, left) in [
            (FolderContents::MoveToParent, vec![row("a", 0, 2), row("c", 1, 1), row("d", 1, 0)], 2),
            (FolderContents::Delete, vec![row("a", 0, 0), row("d", 1, 0)], 0),
        ] {
            let db = Database::in_memory().unwrap();
            let a = folder(&db, "a", None);
            let b = folder(&db, "b", Some(&a));
            let c = folder(&db, "c", Some(&b));
            folder(&db, "d", Some(&a));
            for (name, parent) in [("x", &b), ("y", &c)] {
                let mut draft = connections::sample(name, "h");
                draft.folder_id = Some(parent.clone());
                db.save_connection(None, draft).unwrap();
            }
            db.delete_folder(&b, contents).unwrap();
            assert_eq!(view(&db), expected);
            assert_eq!(db.library().unwrap().connections.len(), left);
        }
    }

    #[test]
    fn les_valeurs_par_defaut_viennent_du_dossier_le_plus_proche() {
        let db = Database::in_memory().unwrap();
        let bastion = db.save_connection(None, connections::sample("bastion", "b")).unwrap();
        let mut draft = FolderDraft { name: "a".into(), ..Default::default() };
        draft.defaults.username = Some("root".into());
        draft.defaults.jump_connection_id = Some(bastion.clone());
        let a = db.save_folder(None, draft).unwrap();
        let mut draft = FolderDraft { name: "b".into(), parent_id: Some(a.clone()), ..Default::default() };
        draft.defaults.username = Some("deploy".into());
        let b = db.save_folder(None, draft).unwrap();

        let folders = db.library().unwrap().folders;
        assert_eq!(folders[1].defaults.jump_connection_id, None);
        let inherited = &folders[1].inherited;
        assert_eq!(inherited.username, Some(Inherited { value: "deploy".into(), folder_id: b }));
        assert_eq!(
            inherited.jump_connection_id,
            Some(Inherited { value: bastion.clone(), folder_id: a.clone() })
        );
        // Sans ce bastion, les connexions du dossier partiraient en direct.
        let error = db.delete_connections(&[bastion]).unwrap_err();
        assert!(error.message.contains("dossier « a »"), "{}", error.message);
        db.delete_folder(&a, FolderContents::Delete).unwrap();
    }

    #[test]
    fn supprimer_un_dossier_ne_prive_personne_de_son_bastion() {
        let db = Database::in_memory().unwrap();
        let a = folder(&db, "a", None);
        let mut bastion = connections::sample("bastion", "b");
        bastion.folder_id = Some(a.clone());
        let bastion = db.save_connection(None, bastion).unwrap();
        let mut target = connections::sample("cible", "c");
        target.jump_connection_id = Some(bastion);
        db.save_connection(None, target).unwrap();
        assert!(db.delete_folder(&a, FolderContents::Delete).is_err());
        assert_eq!(view(&db), [row("a", 0, 1)]);
        db.delete_folder(&a, FolderContents::MoveToParent).unwrap();
    }
}

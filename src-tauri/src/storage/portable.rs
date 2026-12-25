//! Échange de connexions avec d'autres outils : aperçu, doublons, import en une transaction, export.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::{
    Color, ConnectionDraft, Database, Environment, FolderDefaults, FolderDraft, Icon, connections, folders,
};
use crate::error::{AppError, AppResult};

/// Une connexion trouvée dans un fichier. `key` ne sert qu'à relier les bastions entre eux.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct ImportItem {
    pub key: String,
    pub selected: bool,
    /// Même hôte, même port et même utilisateur qu'une connexion enregistrée.
    pub duplicate: bool,
    pub favorite: bool,
    pub folder_path: Vec<String>,
    pub jump_key: Option<String>,
    pub warnings: Vec<String>,
    pub connection: ConnectionDraft,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct ImportFolder {
    pub path: Vec<String>,
    pub environment: Option<Environment>,
    pub color: Option<Color>,
    pub icon: Option<Icon>,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub key_path: Option<String>,
    /// `key` de la connexion qui sert de bastion par défaut.
    #[serde(default)]
    pub jump_key: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct SkippedEntry {
    pub name: String,
    pub reason: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct ImportPreview {
    /// Nom du format reconnu, affiché tel quel.
    pub source: String,
    pub folders: Vec<ImportFolder>,
    pub items: Vec<ImportItem>,
    pub skipped: Vec<SkippedEntry>,
}

impl ImportPreview {
    /// Ajoute l'entrée si elle est valide. Sinon elle est listée avec la raison du refus.
    pub fn push(&mut self, mut item: ImportItem) {
        let name = item.connection.name.clone();
        match item.connection.normalized() {
            Ok(connection) => {
                item.connection = connection;
                self.items.push(item);
            }
            Err(error) => self.skipped.push(SkippedEntry { name, reason: error.message }),
        }
    }
}

type Target = (String, u16, Option<String>);

fn target(draft: &ConnectionDraft) -> Target {
    (draft.host.to_lowercase(), draft.port, draft.username.clone())
}

impl Database {
    /// Les doublons sont signalés et décochés, jamais écartés en silence.
    pub fn mark_duplicates(&self, preview: &mut ImportPreview) -> AppResult<()> {
        let known = self.targets()?;
        for item in &mut preview.items {
            item.duplicate = known.contains_key(&target(&item.connection));
            item.selected = !item.duplicate;
        }
        Ok(())
    }

    fn targets(&self) -> AppResult<HashMap<Target, String>> {
        let connections = connections::all(&*self.lock()?)?;
        Ok(connections.into_iter().map(|c| (target(&c.draft), c.id)).collect())
    }

    /// Tout ou rien. Retourne le nombre de connexions créées.
    pub fn import(
        &self,
        items: Vec<ImportItem>,
        import_folders: &[ImportFolder],
        parent: Option<&str>,
    ) -> AppResult<u32> {
        let known = self.targets()?;
        let mut guard = self.lock()?;
        let tx = guard.transaction()?;
        let mut paths: HashMap<Vec<String>, String> = HashMap::new();
        let mut created: HashMap<String, String> = HashMap::new();
        let mut jumps = Vec::new();
        let mut folder_jumps = Vec::new();
        let mut count = 0;

        for item in items {
            let draft = item.connection.normalized()?;
            if !item.selected {
                // Un bastion déjà enregistré reste utilisable par les connexions importées.
                if let Some(id) = known.get(&target(&draft)) {
                    created.insert(item.key, id.clone());
                }
                continue;
            }
            let mut folder_id = parent.map(str::to_owned);
            for depth in 1..=item.folder_path.len() {
                let path = item.folder_path[..depth].to_vec();
                if let Some(id) = paths.get(&path) {
                    folder_id = Some(id.clone());
                    continue;
                }
                let look = import_folders.iter().find(|folder| folder.path == path);
                let draft = FolderDraft {
                    name: item.folder_path[depth - 1].clone(),
                    parent_id: folder_id,
                    environment: look.and_then(|f| f.environment),
                    color: look.and_then(|f| f.color),
                    icon: look.and_then(|f| f.icon),
                    defaults: FolderDefaults {
                        username: look.and_then(|f| f.username.clone()),
                        key_path: look.and_then(|f| f.key_path.clone()),
                        jump_connection_id: None,
                    },
                }
                .normalized()?;
                let id = folders::insert(&tx, &draft)?;
                folders::set_defaults(&tx, &id, &draft.defaults)?;
                if let Some(jump) = look.and_then(|f| f.jump_key.clone()) {
                    folder_jumps.push((id.clone(), draft, jump));
                }
                paths.insert(path, id.clone());
                folder_id = Some(id);
            }
            let draft = ConnectionDraft {
                folder_id,
                jump_connection_id: None,
                // Un fichier ne peut pas désigner un secret de ce coffre.
                login_secret_id: None,
                sudo_secret_id: None,
                ..draft
            };
            let id = connections::insert(&tx, &draft, item.favorite)?;
            count += 1;
            if let Some(jump) = item.jump_key {
                jumps.push((id.clone(), draft.name, jump));
            }
            created.insert(item.key, id);
        }
        for (id, name, jump) in jumps {
            // Sans son bastion, la connexion partirait en direct : l'import est refusé.
            let bastion = created.get(&jump).ok_or_else(|| {
                AppError::invalid(format!("« {name} » passe par un bastion qui n'est pas sélectionné."))
                    .action("Sélectionnez aussi ce bastion, ou décochez cette connexion.")
            })?;
            connections::set_jump(&tx, &id, bastion)?;
        }
        for (id, draft, jump) in folder_jumps {
            let bastion = created.get(&jump).ok_or_else(|| {
                AppError::invalid(format!(
                    "Le dossier « {} » passe par un bastion qui n'est pas sélectionné.",
                    draft.name
                ))
                .action("Sélectionnez aussi ce bastion.")
            })?;
            let defaults = FolderDefaults { jump_connection_id: Some(bastion.clone()), ..draft.defaults };
            folders::set_defaults(&tx, &id, &defaults)?;
        }
        tx.commit()?;
        Ok(count)
    }

    /// Contenu d'un fichier d'export. Vortex n'enregistre aucun secret, il n'y en a donc aucun ici.
    pub fn export(&self) -> AppResult<(Vec<ImportFolder>, Vec<ImportItem>)> {
        let library = self.library()?;
        let mut paths: HashMap<&str, Vec<String>> = HashMap::new();
        let mut look = Vec::new();
        for folder in &library.folders {
            let mut path =
                folder.parent_id.as_deref().and_then(|id| paths.get(id)).cloned().unwrap_or_default();
            path.push(folder.name.clone());
            look.push(ImportFolder {
                path: path.clone(),
                environment: folder.own_environment,
                color: folder.color,
                icon: folder.icon,
                username: folder.defaults.username.clone(),
                key_path: folder.defaults.key_path.clone(),
                jump_key: folder.defaults.jump_connection_id.clone(),
            });
            paths.insert(&folder.id, path);
        }
        let items = library
            .connections
            .iter()
            .map(|c| ImportItem {
                key: c.id.clone(),
                selected: true,
                duplicate: false,
                favorite: c.favorite,
                folder_path: c
                    .draft
                    .folder_id
                    .as_deref()
                    .and_then(|id| paths.get(id))
                    .cloned()
                    .unwrap_or_default(),
                jump_key: c.draft.jump_connection_id.clone(),
                warnings: vec![],
                connection: ConnectionDraft {
                    folder_id: None,
                    jump_connection_id: None,
                    login_secret_id: None,
                    sudo_secret_id: None,
                    ..c.draft.clone()
                },
            })
            .collect();
        Ok((look, items))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(key: &str, host: &str, path: &[&str], jump: Option<&str>) -> ImportItem {
        ImportItem {
            key: key.into(),
            selected: true,
            duplicate: false,
            favorite: false,
            folder_path: path.iter().map(|&p| p.into()).collect(),
            jump_key: jump.map(Into::into),
            warnings: vec![],
            connection: connections::sample(key, host),
        }
    }

    #[test]
    fn un_export_reimporte_redonne_la_meme_bibliotheque() {
        let source = Database::in_memory().unwrap();
        let look = [ImportFolder {
            path: vec!["PROD".into()],
            environment: Some(Environment::Production),
            color: None,
            icon: Some(Icon::Cloud),
            username: Some("root".into()),
            key_path: None,
            jump_key: Some("bastion".into()),
        }];
        // Le bastion arrive après la connexion qui l'utilise.
        let items = vec![
            item("cible", "c", &["PROD", "Web"], Some("bastion")),
            item("bastion", "b", &["PROD"], None),
        ];
        assert_eq!(source.import(items, &look, None).unwrap(), 2);

        let (look, items) = source.export().unwrap();
        let copy = Database::in_memory().unwrap();
        copy.import(items, &look, None).unwrap();
        let library = copy.library().unwrap();
        let folders: Vec<_> =
            library.folders.iter().map(|f| (f.name.as_str(), f.depth, f.environment)).collect();
        assert_eq!(
            folders,
            [("PROD", 0, Some(Environment::Production)), ("Web", 1, Some(Environment::Production))]
        );
        assert_eq!(library.folders[0].icon, Some(Icon::Cloud));
        assert_eq!(library.folders[0].defaults.username.as_deref(), Some("root"));
        assert_eq!(library.folders[0].defaults.jump_connection_id.as_ref(), Some(&library.connections[0].id));
        assert_eq!(
            library.connections[1].draft.jump_connection_id.as_ref(),
            Some(&library.connections[0].id)
        );
    }

    #[test]
    fn les_doublons_sont_decoches_mais_servent_de_bastion() {
        let db = Database::in_memory().unwrap();
        let bastion = db.save_connection(None, connections::sample("b", "B.example")).unwrap();
        let mut preview = ImportPreview {
            items: vec![item("x", "b.example", &[], None), item("cible", "c", &[], Some("x"))],
            ..Default::default()
        };
        db.mark_duplicates(&mut preview).unwrap();
        assert_eq!(preview.items.iter().map(|i| i.selected).collect::<Vec<_>>(), [false, true]);
        assert_eq!(db.import(preview.items, &[], None).unwrap(), 1);
        let library = db.library().unwrap();
        assert_eq!(library.connections[1].draft.jump_connection_id, Some(bastion));
    }

    #[test]
    fn un_import_sans_son_bastion_est_refuse_en_entier() {
        let db = Database::in_memory().unwrap();
        let mut bastion = item("b", "b", &[], None);
        bastion.selected = false;
        assert!(db.import(vec![bastion, item("c", "c", &["Dossier"], Some("b"))], &[], None).is_err());
        let library = db.library().unwrap();
        assert!(library.folders.is_empty() && library.connections.is_empty());
    }
}

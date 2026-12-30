//! Espaces de travail : des onglets et leur disposition, sans aucun contenu de terminal.

use rusqlite::params;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::validation::{self as check, Text};
use super::{Color, Database, connections, new_id, now};
use crate::error::{AppError, AppResult};

const MAX_TABS: usize = 50;
const MAX_PANES: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum SplitDirection {
    /// Panneaux côte à côte.
    Row,
    /// Panneaux l'un au-dessus de l'autre.
    Column,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case", rename_all_fields = "camelCase")]
#[ts(export)]
pub enum SavedLayout {
    Pane {
        connection_id: String,
    },
    /// `ratio` est la part du premier panneau, entre 0 et 1.
    Split {
        direction: SplitDirection,
        ratio: f64,
        first: Box<SavedLayout>,
        second: Box<SavedLayout>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SavedTab {
    pub name: Option<String>,
    /// Absente des espaces enregistrés avant la version 0.2.2.
    #[serde(default)]
    pub color: Option<Color>,
    pub layout: SavedLayout,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct Workspace {
    pub id: String,
    pub name: String,
    pub tabs: Vec<SavedTab>,
}

impl SavedLayout {
    fn panes(&self) -> Vec<&str> {
        match self {
            Self::Pane { connection_id } => vec![connection_id],
            Self::Split { first, second, .. } => [first.panes(), second.panes()].concat(),
        }
    }

    fn valid(&self) -> bool {
        match self {
            Self::Pane { .. } => true,
            Self::Split { ratio, first, second, .. } => {
                (0.05..=0.95).contains(ratio) && first.valid() && second.valid()
            }
        }
    }

    /// Retire les panneaux dont la connexion n'existe plus.
    fn keep(self, exists: &impl Fn(&str) -> bool) -> Option<Self> {
        match self {
            Self::Pane { connection_id } => exists(&connection_id).then_some(Self::Pane { connection_id }),
            Self::Split { direction, ratio, first, second } => {
                match (first.keep(exists), second.keep(exists)) {
                    (Some(first), Some(second)) => {
                        Some(Self::Split { direction, ratio, first: first.into(), second: second.into() })
                    }
                    (one, other) => one.or(other),
                }
            }
        }
    }
}

impl Database {
    /// Enregistre sous un nouveau nom, ou remplace l'espace `id`.
    pub fn save_workspace(&self, id: Option<&str>, name: &str, tabs: &[SavedTab]) -> AppResult<String> {
        let name = check::required(name, "Le nom", Text::Line(120))?;
        if tabs.is_empty() || tabs.len() > MAX_TABS {
            return Err(AppError::invalid(format!(
                "Un espace de travail contient entre 1 et {MAX_TABS} onglets."
            )));
        }
        for tab in tabs {
            check::optional(tab.name.as_deref(), "Le nom d'un onglet", Text::Line(120))?;
            if !tab.layout.valid() || tab.layout.panes().len() > MAX_PANES {
                return Err(AppError::invalid("La disposition d'un onglet n'est pas valide."));
            }
        }
        let json = serde_json::to_string(tabs)
            .map_err(|_| AppError::invalid("La disposition d'un onglet n'est pas valide."))?;
        let connection = self.lock()?;
        let (id, changed) = match id {
            Some(id) => (
                id.to_owned(),
                connection.execute(
                    "UPDATE workspace SET name = ?2, tabs = ?3, updated_at = ?4
                     WHERE id = ?1 AND deleted_at IS NULL",
                    params![id, name, json, now()],
                )?,
            ),
            None => {
                let id = new_id();
                let changed = connection.execute(
                    "INSERT INTO workspace (id, name, tabs, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?4)",
                    params![id, name, json, now()],
                )?;
                (id, changed)
            }
        };
        if changed == 0 { Err(missing()) } else { Ok(id) }
    }

    /// Les serveurs supprimés depuis n'y figurent plus.
    pub fn workspaces(&self) -> AppResult<Vec<Workspace>> {
        let connection = self.lock()?;
        let known: std::collections::HashSet<String> =
            connections::all(&connection)?.into_iter().map(|c| c.id).collect();
        let mut statement = connection.prepare(
            "SELECT id, name, tabs FROM workspace WHERE deleted_at IS NULL ORDER BY name COLLATE NOCASE, id",
        )?;
        let rows: Vec<Workspace> = statement
            .query_map([], |row| {
                Ok(Workspace { id: row.get(0)?, name: row.get(1)?, tabs: connections::json(row, 2)? })
            })?
            .collect::<Result<_, _>>()?;
        let keep = |tab: SavedTab| {
            let layout = tab.layout.clone().keep(&|id| known.contains(id))?;
            Some(SavedTab { layout, ..tab })
        };
        Ok(rows
            .into_iter()
            .map(|w| Workspace { tabs: w.tabs.into_iter().filter_map(keep).collect(), ..w })
            .collect())
    }

    pub fn delete_workspace(&self, id: &str) -> AppResult<()> {
        let changed = self.lock()?.execute(
            "UPDATE workspace SET deleted_at = ?2 WHERE id = ?1 AND deleted_at IS NULL",
            params![id, now()],
        )?;
        if changed == 0 { Err(missing()) } else { Ok(()) }
    }
}

fn missing() -> AppError {
    AppError::missing("Cet espace de travail n'existe plus.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use connections::sample;

    fn pane(id: &str) -> SavedLayout {
        SavedLayout::Pane { connection_id: id.into() }
    }

    fn split(first: SavedLayout, second: SavedLayout, ratio: f64) -> SavedLayout {
        SavedLayout::Split {
            direction: SplitDirection::Row,
            ratio,
            first: first.into(),
            second: second.into(),
        }
    }

    #[test]
    fn un_espace_se_relit_sans_les_serveurs_supprimes() {
        let db = Database::in_memory().unwrap();
        let ids: Vec<_> =
            ["a", "b", "c"].iter().map(|n| db.save_connection(None, sample(n, n)).unwrap()).collect();
        let tabs = [
            SavedTab {
                name: Some("Cluster".into()),
                color: Some(Color::Violet),
                layout: split(pane(&ids[0]), split(pane(&ids[1]), pane(&ids[2]), 0.5), 0.4),
            },
            SavedTab { name: None, color: None, layout: pane(&ids[1]) },
        ];
        let id = db.save_workspace(None, " Production ", &tabs).unwrap();
        assert_eq!(db.workspaces().unwrap()[0].tabs, tabs);

        db.delete_connections(&ids[1..2]).unwrap();
        let saved = db.workspaces().unwrap().remove(0);
        assert_eq!(saved.name, "Production");
        assert_eq!(saved.tabs.len(), 1);
        assert_eq!(saved.tabs[0].layout, split(pane(&ids[0]), pane(&ids[2]), 0.4));
        db.delete_workspace(&id).unwrap();
        assert!(db.workspaces().unwrap().is_empty() && db.delete_workspace(&id).is_err());
    }

    #[test]
    fn un_espace_d_une_ancienne_version_se_lit_sans_couleur() {
        let old = r#"[{"name":"web","layout":{"kind":"pane","connectionId":"a"}}]"#;
        let tabs: Vec<SavedTab> = serde_json::from_str(old).unwrap();
        assert_eq!(tabs, [SavedTab { name: Some("web".into()), color: None, layout: pane("a") }]);
    }

    #[test]
    fn une_disposition_incoherente_est_refusee() {
        let db = Database::in_memory().unwrap();
        let tab = |layout| [SavedTab { name: None, color: None, layout }];
        assert!(db.save_workspace(None, "x", &[]).is_err());
        assert!(db.save_workspace(None, "x", &tab(split(pane("a"), pane("b"), 1.5))).is_err());
        let many = (0..MAX_PANES).fold(pane("a"), |layout, _| split(layout, pane("a"), 0.5));
        assert!(db.save_workspace(None, "x", &tab(many)).is_err());
    }
}

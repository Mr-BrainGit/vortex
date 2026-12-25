//! Chemin complet vers un serveur : ses bastions dans l'ordre, puis lui-même.

use std::collections::HashMap;

use super::{
    AuthMethod, ConnectionDraft, Database, Encoding, FolderNode, Protocol, SerialOptions, connections,
    folders,
};
use crate::error::{AppError, AppResult};

/// Une étape du chemin, avec les valeurs héritées de son dossier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hop {
    /// Absent pour une connexion en cours de saisie : rien ne peut lui être associé.
    pub id: Option<String>,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub username: Option<String>,
    pub auth: AuthMethod,
    pub key_path: Option<String>,
    pub timeout_seconds: u16,
    pub legacy_algorithms: bool,
    /// Secret du coffre à utiliser pour s'identifier.
    pub login_secret: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Route {
    /// Jamais vide. Le dernier est le serveur demandé. Les autres, des bastions, parlent SSH.
    pub hops: Vec<Hop>,
    /// Protocole du dernier.
    pub protocol: Protocol,
    pub serial: SerialOptions,
    pub encoding: Encoding,
    pub startup_command: Option<String>,
}

impl Database {
    pub fn route(&self, connection_id: &str) -> AppResult<Route> {
        let draft = connections::get(&*self.lock()?, connection_id)?.draft;
        self.resolve(Some(connection_id), draft, true)
    }

    pub fn protocol(&self, connection_id: &str) -> AppResult<Protocol> {
        Ok(connections::get(&*self.lock()?, connection_id)?.draft.protocol)
    }

    /// Chemin d'une connexion en cours de saisie, pour la tester avant de l'enregistrer.
    pub fn draft_route(&self, connection_id: Option<&str>, draft: ConnectionDraft) -> AppResult<Route> {
        self.resolve(connection_id, draft.normalized()?, false)
    }

    fn resolve(&self, id: Option<&str>, draft: ConnectionDraft, saved: bool) -> AppResult<Route> {
        let connection = self.lock()?;
        let folders: HashMap<String, FolderNode> =
            folders::all(&connection)?.into_iter().map(|folder| (folder.id.clone(), folder)).collect();
        let protocol = draft.protocol;
        let serial = draft.options.serial.clone();
        let encoding = draft.options.encoding;
        let startup_command = draft.options.startup_command.clone();
        let mut visited: Vec<String> = id.map(str::to_owned).into_iter().collect();
        let mut hops = Vec::new();
        let mut current = draft;
        let mut current_id = id.filter(|_| saved).map(str::to_owned);
        loop {
            let inherited = current.folder_id.as_ref().and_then(|id| folders.get(id)).map(|f| &f.inherited);
            let jump = current.jump_connection_id.clone().or_else(|| {
                if current.options.direct || current.protocol == Protocol::Serial {
                    return None;
                }
                // Le bastion d'un dossier peut y être rangé : il ne passe pas par lui-même.
                inherited
                    .and_then(|i| i.jump_connection_id.as_ref())
                    .map(|i| i.value.clone())
                    .filter(|jump| visited.last() != Some(jump))
            });
            hops.push(Hop {
                id: current_id,
                username: current
                    .username
                    .clone()
                    .or_else(|| inherited.and_then(|i| i.username.as_ref()).map(|i| i.value.clone())),
                key_path: match current.auth_method {
                    AuthMethod::Key => current
                        .options
                        .key_path
                        .clone()
                        .or_else(|| inherited.and_then(|i| i.key_path.as_ref()).map(|i| i.value.clone())),
                    _ => None,
                },
                name: current.name,
                host: current.host,
                port: current.port,
                auth: current.auth_method,
                timeout_seconds: current.options.timeout_seconds,
                legacy_algorithms: current.options.legacy_algorithms,
                login_secret: current.login_secret_id,
            });
            let Some(jump) = jump else { break };
            if visited.contains(&jump) {
                return Err(AppError::invalid("Les bastions de cette connexion forment une boucle.")
                    .action("Vérifiez le bastion de la connexion et celui de son dossier."));
            }
            current = connections::get(&connection, &jump)?.draft;
            if !current.protocol.is_ssh() {
                return Err(AppError::invalid(format!(
                    "« {} » sert de bastion, mais n'est pas un serveur SSH.",
                    current.name
                ))
                .action("Choisissez un autre bastion."));
            }
            current_id = Some(jump.clone());
            visited.push(jump);
        }
        hops.reverse();
        Ok(Route { hops, protocol, serial, encoding, startup_command })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::FolderDraft;
    use connections::sample;

    fn names(route: &Route) -> Vec<&str> {
        route.hops.iter().map(|hop| hop.name.as_str()).collect()
    }

    #[test]
    fn les_bastions_se_suivent_du_plus_proche_au_serveur() {
        let db = Database::in_memory().unwrap();
        let first = db.save_connection(None, sample("entrée", "a")).unwrap();
        let mut second = sample("relais", "b");
        second.jump_connection_id = Some(first);
        let second = db.save_connection(None, second).unwrap();
        let mut target = sample("cible", "c");
        target.jump_connection_id = Some(second);
        let target = db.save_connection(None, target).unwrap();
        assert_eq!(names(&db.route(&target).unwrap()), ["entrée", "relais", "cible"]);
    }

    #[test]
    fn une_connexion_herite_de_son_dossier_sauf_choix_contraire() {
        let db = Database::in_memory().unwrap();
        let folder = db.save_folder(None, FolderDraft { name: "PROD".into(), ..Default::default() }).unwrap();
        let place = |name: &str| ConnectionDraft { folder_id: Some(folder.clone()), ..sample(name, name) };
        let bastion = db.save_connection(None, place("bastion")).unwrap();
        let mut draft = FolderDraft { name: "PROD".into(), ..Default::default() };
        draft.defaults.username = Some("deploy".into());
        draft.defaults.key_path = Some("/cle".into());
        draft.defaults.jump_connection_id = Some(bastion.clone());
        db.save_folder(Some(&folder), draft).unwrap();

        let mut web = place("web");
        web.username = None;
        web.auth_method = AuthMethod::Key;
        let route = db.draft_route(None, web.clone()).unwrap();
        assert_eq!(names(&route), ["bastion", "web"]);
        assert_eq!(route.hops[1].username.as_deref(), Some("deploy"));
        assert_eq!(route.hops[1].key_path.as_deref(), Some("/cle"));

        web.options.direct = true;
        web.username = Some("root".into());
        let route = db.draft_route(None, web).unwrap();
        assert_eq!((names(&route), route.hops[0].username.as_deref()), (vec!["web"], Some("root")));
        // Le bastion du dossier s'ouvre directement.
        assert_eq!(names(&db.route(&bastion).unwrap()), ["bastion"]);
    }

    #[test]
    fn une_boucle_par_les_dossiers_est_refusee() {
        let db = Database::in_memory().unwrap();
        let folder = |name: &str| FolderDraft { name: name.into(), ..Default::default() };
        let (a, b) = (db.save_folder(None, folder("a")).unwrap(), db.save_folder(None, folder("b")).unwrap());
        let place =
            |name: &str, id: &str| ConnectionDraft { folder_id: Some(id.into()), ..sample(name, name) };
        let (x, y) = (
            db.save_connection(None, place("x", &a)).unwrap(),
            db.save_connection(None, place("y", &b)).unwrap(),
        );
        for (id, name, jump) in [(&a, "a", &y), (&b, "b", &x)] {
            let mut draft = folder(name);
            draft.defaults.jump_connection_id = Some(jump.clone());
            db.save_folder(Some(id), draft).unwrap();
        }
        assert!(db.route(&x).unwrap_err().message.contains("boucle"));
    }
}

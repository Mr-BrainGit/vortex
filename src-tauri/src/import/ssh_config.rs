//! Lecture de `~/.ssh/config` selon les règles d'OpenSSH : la première valeur trouvée l'emporte,
//! `Host` accepte jokers et négations, `Include` est suivi. Aucune commande n'est exécutée :
//! les blocs `Match`, qui peuvent en lancer, sont ignorés et signalés.

use std::path::{Path, PathBuf};

use super::{draft, item, link_jump, read};
use crate::error::AppResult;
use crate::storage::{AuthMethod, ImportPreview, SkippedEntry};

const MAX_INCLUDE_DEPTH: usize = 16;
/// Un fichier qui s'inclut plusieurs fois lui-même serait sinon relu des milliards de fois.
const MAX_INCLUDES: usize = 512;
/// Sans équivalent dans Vortex pour l'instant : l'aperçu les signale au lieu de les perdre en silence.
const REPORTED: [&str; 6] =
    ["proxycommand", "localforward", "remoteforward", "dynamicforward", "certificatefile", "forwardagent"];

#[derive(Clone)]
enum Condition {
    Always,
    Host(Vec<String>),
    Never,
}

struct Directive {
    /// Un `Include` placé dans un bloc hérite de la condition de ce bloc.
    conditions: Vec<Condition>,
    key: String,
    value: String,
}

#[derive(Default)]
struct Config {
    directives: Vec<Directive>,
    aliases: Vec<String>,
    has_match: bool,
    includes: usize,
}

pub fn parse(path: &Path, home: &Path) -> AppResult<ImportPreview> {
    let mut config = Config::default();
    let text = String::from_utf8_lossy(&read(path)?).into_owned();
    config.read(&text, home, &[], 0);
    Ok(config.preview())
}

impl Config {
    fn read(&mut self, text: &str, home: &Path, outer: &[Condition], depth: usize) {
        let mut condition = Condition::Always;
        for line in text.lines() {
            let Some((key, words)) = tokenize(line) else { continue };
            match key.as_str() {
                "host" => {
                    for word in &words {
                        if !word.contains(['*', '?', '!']) && !self.aliases.contains(word) {
                            self.aliases.push(word.clone());
                        }
                    }
                    condition = Condition::Host(words);
                }
                "match" => {
                    let all = words.len() == 1 && words[0].eq_ignore_ascii_case("all");
                    self.has_match |= !all;
                    condition = if all { Condition::Always } else { Condition::Never };
                }
                "include" => {
                    if depth >= MAX_INCLUDE_DEPTH || matches!(condition, Condition::Never) {
                        continue;
                    }
                    let mut conditions = outer.to_vec();
                    conditions.push(condition.clone());
                    for file in words.iter().flat_map(|word| expand(word, home)) {
                        if self.includes >= MAX_INCLUDES {
                            break;
                        }
                        self.includes += 1;
                        // Comme OpenSSH, un fichier inclus illisible est ignoré.
                        if let Ok(bytes) = read(&file) {
                            self.read(&String::from_utf8_lossy(&bytes), home, &conditions, depth + 1);
                        }
                    }
                }
                _ => {
                    let mut conditions = outer.to_vec();
                    conditions.push(condition.clone());
                    // Une commande garde ses espaces et ses guillemets.
                    let value = if matches!(key.as_str(), "remotecommand" | "proxycommand") {
                        raw_value(line)
                    } else {
                        words.first().cloned().unwrap_or_default()
                    };
                    self.directives.push(Directive { conditions, key, value });
                }
            }
        }
    }

    fn matching<'a>(&'a self, alias: &'a str) -> impl Iterator<Item = &'a Directive> {
        self.directives.iter().filter(move |directive| {
            directive.conditions.iter().all(|condition| match condition {
                Condition::Always => true,
                Condition::Never => false,
                Condition::Host(patterns) => host_matches(patterns, alias),
            })
        })
    }

    fn get<'a>(&'a self, alias: &'a str, key: &str) -> Option<&'a str> {
        self.matching(alias).find(|d| d.key == key).map(|d| d.value.as_str()).filter(|v| !v.is_empty())
    }

    fn host(&self, alias: &str) -> String {
        match self.get(alias, "hostname") {
            Some(name) => name.replace("%h", alias).replace("%%", "%"),
            None => alias.to_owned(),
        }
    }

    fn port(&self, alias: &str) -> u16 {
        self.get(alias, "port").and_then(|p| p.parse().ok()).unwrap_or(22)
    }

    fn user(&self, alias: &str) -> Option<String> {
        self.get(alias, "user").map(str::to_owned)
    }

    fn preview(&self) -> ImportPreview {
        let mut preview = ImportPreview { source: "Configuration SSH".to_owned(), ..Default::default() };
        for alias in &self.aliases {
            let mut connection = draft(alias, &self.host(alias));
            connection.port = self.port(alias);
            connection.username = self.user(alias);
            if let Some(path) = self.get(alias, "identityfile").filter(|p| !p.eq_ignore_ascii_case("none")) {
                connection.auth_method = AuthMethod::Key;
                connection.options.key_path = Some(path.to_owned());
            }
            if let Some(seconds) = self.get(alias, "connecttimeout").and_then(|t| t.parse().ok()) {
                connection.options.timeout_seconds = std::cmp::Ord::clamp(seconds, 1, 300);
            }
            connection.options.startup_command = self
                .get(alias, "remotecommand")
                .filter(|c| !c.eq_ignore_ascii_case("none"))
                .map(str::to_owned);
            let mut entry = item(format!("ssh:{alias}"), connection);
            let ignored: Vec<&str> = REPORTED
                .into_iter()
                .filter(|key| self.get(alias, key).is_some_and(|v| !matches!(v, "none" | "no")))
                .collect();
            if !ignored.is_empty() {
                entry.warnings.push(format!("Options non reprises : {}.", ignored.join(", ")));
            }
            preview.push(entry);
        }
        for alias in &self.aliases {
            let Some(jump) = self.get(alias, "proxyjump").filter(|j| !j.eq_ignore_ascii_case("none")) else {
                continue;
            };
            let Some(index) = preview.items.iter().position(|i| i.key == format!("ssh:{alias}")) else {
                continue;
            };
            if jump.contains(',') {
                preview.items[index]
                    .warnings
                    .push("Seul le dernier bastion de la chaîne est repris.".to_owned());
            }
            let last = jump.rsplit(',').next().unwrap_or(jump).trim();
            let (user, host, port) = destination(last);
            let port = port.unwrap_or_else(|| self.port(host));
            let user = user.map(str::to_owned).or_else(|| self.user(host));
            link_jump(&mut preview, index, &self.host(host), port, user);
        }
        if self.has_match {
            preview.skipped.push(SkippedEntry {
                name: "Blocs Match".to_owned(),
                reason: "Ils dépendent de conditions que Vortex n'évalue pas.".to_owned(),
            });
        }
        preview
    }
}

/// `[utilisateur@]hôte[:port]`, avec crochets facultatifs pour IPv6.
fn destination(value: &str) -> (Option<&str>, &str, Option<u16>) {
    let value = value.strip_prefix("ssh://").unwrap_or(value);
    let (user, rest) = match value.rsplit_once('@') {
        Some((user, rest)) => (Some(user), rest),
        None => (None, value),
    };
    if let Some((host, port)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
        return (user, host, port.strip_prefix(':').and_then(|p| p.parse().ok()));
    }
    match rest.rsplit_once(':') {
        Some((host, port)) if !host.contains(':') => (user, host, port.parse().ok()),
        _ => (user, rest, None),
    }
}

/// `Clé valeur`, `Clé=valeur`, guillemets et commentaires de fin de ligne.
fn tokenize(line: &str) -> Option<(String, Vec<String>)> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let end = line.find(|c: char| c.is_whitespace() || c == '=').unwrap_or(line.len());
    let key = line[..end].to_ascii_lowercase();
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quoted = false;
    for c in raw_value(line).chars() {
        match c {
            '"' => {
                quoted = !quoted;
                word.get_or_insert_default();
            }
            '#' if !quoted && word.is_none() => break,
            c if c.is_whitespace() && !quoted => words.extend(word.take()),
            c => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    Some((key, words))
}

fn raw_value(line: &str) -> String {
    let line = line.trim();
    let end = line.find(|c: char| c.is_whitespace() || c == '=').unwrap_or(line.len());
    let rest = line[end..].trim_start();
    rest.strip_prefix('=').unwrap_or(rest).trim().to_owned()
}

/// Une négation qui correspond écarte tout le bloc.
fn host_matches(patterns: &[String], alias: &str) -> bool {
    let mut matched = false;
    for pattern in patterns {
        match pattern.strip_prefix('!') {
            Some(negated) if wildcard(negated, alias) => return false,
            Some(_) => {}
            None => matched |= wildcard(pattern, alias),
        }
    }
    matched
}

/// `*` et `?`, sans retour arrière exponentiel.
fn wildcard(pattern: &str, text: &str) -> bool {
    let (pattern, text): (Vec<char>, Vec<char>) = (pattern.chars().collect(), text.chars().collect());
    let (mut p, mut t, mut star) = (0, 0, None);
    while t < text.len() {
        if p < pattern.len() && pattern[p] == '*' {
            star = Some((p, t));
            p += 1;
        } else if p < pattern.len() && (pattern[p] == '?' || pattern[p] == text[t]) {
            p += 1;
            t += 1;
        } else if let Some((at, from)) = star {
            star = Some((at, from + 1));
            p = at + 1;
            t = from + 1;
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|&c| c == '*')
}

/// Chemins d'un `Include`, relatifs à `~/.ssh`, dans l'ordre alphabétique.
fn expand(pattern: &str, home: &Path) -> Vec<PathBuf> {
    let full = match pattern.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None => home.join(".ssh").join(pattern),
    };
    let mut found = vec![PathBuf::new()];
    for part in full.components() {
        let name = part.as_os_str().to_string_lossy().into_owned();
        if !name.contains(['*', '?']) {
            for path in &mut found {
                path.push(part);
            }
            continue;
        }
        found = found
            .iter()
            .filter_map(|directory| std::fs::read_dir(directory).ok())
            .flat_map(|entries| entries.flatten())
            .filter(|entry| {
                let file = entry.file_name().to_string_lossy().into_owned();
                (name.starts_with('.') || !file.starts_with('.')) && wildcard(&name, &file)
            })
            .map(|entry| entry.path())
            .collect();
        found.sort();
    }
    found.retain(|path| path.is_file());
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preview(files: &[(&str, &str)]) -> ImportPreview {
        let home = tempfile::tempdir().unwrap();
        for (name, content) in files {
            let path = home.path().join(".ssh").join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, content).unwrap();
        }
        super::super::read_user_ssh_config(home.path()).unwrap().unwrap()
    }

    #[test]
    fn la_premiere_valeur_l_emporte_et_les_jokers_s_appliquent() {
        let preview = preview(&[(
            "config",
            "# commentaire
Host web db !vieux
    HostName %h.example.org
    User=deploy
Host web
    User ignoré
    Port 2222 # fin de ligne
    IdentityFile \"~/.ssh/ma clé\"
    RemoteCommand tmux new -A -s \"main\"
    LocalForward 8080 localhost:80
Host *
    User admin
    ConnectTimeout 900",
        )]);
        assert_eq!(preview.items.len(), 2);
        let web = &preview.items[0].connection;
        assert_eq!(
            (web.host.as_str(), web.port, web.username.as_deref()),
            ("web.example.org", 2222, Some("deploy"))
        );
        assert_eq!(web.auth_method, AuthMethod::Key);
        assert_eq!(web.options.key_path.as_deref(), Some("~/.ssh/ma clé"));
        assert_eq!(web.options.startup_command.as_deref(), Some("tmux new -A -s \"main\""));
        assert_eq!(web.options.timeout_seconds, 300);
        assert_eq!(preview.items[0].warnings, ["Options non reprises : localforward."]);
        assert_eq!(preview.items[1].connection.port, 22);
    }

    #[test]
    fn les_bastions_sont_relies_ou_ajoutes() {
        let preview = preview(&[(
            "config",
            "Host cible\n ProxyJump bastion\nHost autre\n ProxyJump a,ops@[2001:db8::1]:2200\nHost bastion\n HostName b.example\n User ops\nHost direct\n ProxyJump none",
        )]);
        let key = |name: &str| preview.items.iter().find(|i| i.connection.name == name).unwrap();
        assert_eq!(key("cible").jump_key.as_deref(), Some("ssh:bastion"));
        let added = key("Bastion 2001:db8::1");
        assert_eq!(key("autre").jump_key.as_ref(), Some(&added.key));
        assert_eq!((added.connection.port, added.connection.username.as_deref()), (2200, Some("ops")));
        assert_eq!(key("autre").warnings.len(), 1);
        assert_eq!(key("direct").jump_key, None);
    }

    #[test]
    fn les_inclusions_sont_suivies_sans_boucle_sans_fin() {
        let preview = preview(&[
            ("config", "Include conf.d/*.conf\nInclude config\nHost fin\n User x"),
            ("conf.d/b.conf", "Host b"),
            ("conf.d/a.conf", "Host a"),
            ("conf.d/.cache.conf", "Host cache"),
        ]);
        let names: Vec<_> = preview.items.iter().map(|i| i.connection.name.as_str()).collect();
        assert_eq!(names, ["a", "b", "fin"]);
    }

    #[test]
    fn un_bloc_match_n_est_jamais_evalue() {
        let preview = preview(&[(
            "config",
            "Host a\n User x\nMatch exec \"touch /tmp/interdit\"\n User y\nMatch all\n Port 23",
        )]);
        assert_eq!(preview.items[0].connection.username.as_deref(), Some("x"));
        assert_eq!(preview.items[0].connection.port, 23);
        assert_eq!(preview.skipped[0].name, "Blocs Match");
    }

    #[test]
    fn un_hote_dangereux_est_ecarte_avec_sa_raison() {
        let preview = preview(&[("config", "Host a\n HostName -oProxyCommand=x")]);
        assert!(preview.items.is_empty());
        assert_eq!(preview.skipped[0].name, "a");
    }

    #[test]
    fn les_jokers() {
        for (pattern, text, expected) in [
            ("*", "", true),
            ("a*c", "abbc", true),
            ("a?c", "ac", false),
            ("*.b.*", "a.b.c", true),
            ("a", "ab", false),
        ] {
            assert_eq!(wildcard(pattern, text), expected, "{pattern} {text}");
        }
    }

    #[test]
    fn une_configuration_abimee_ne_fait_rien_planter() {
        let sample =
            "Host a b*\n HostName \"a.exemple\"\n User=x\n Port 2222\n ProxyJump u@[::1]:22,j\nHost j\n";
        crate::hostile::feed(sample, |text| {
            let mut config = Config::default();
            config.read(text, Path::new("/absent"), &[], 0);
            drop(config.preview());
        });
    }

    #[test]
    fn un_fichier_qui_s_inclut_en_boucle_est_lu_sans_attendre() {
        let text = format!("{}Host a\n HostName a.exemple\n", "Include config\n".repeat(20));
        assert_eq!(preview(&[("config", &text)]).items.len(), 1);
    }
}

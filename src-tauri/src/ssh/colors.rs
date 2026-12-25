//! Couleurs du shell distant. Rien n'est écrit sur le serveur : les réglages sont tapés dans le
//! shell qui vient de s'ouvrir, et disparaissent avec lui. Un shell déjà en couleurs les garde.

/// Ce que `$SHELL` permet de reconnaître. Les autres (fish, csh, Windows, équipements réseau)
/// sont laissés tels quels : fish a déjà ses couleurs, et une commande inconnue serait du bruit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shell {
    Bash,
    Zsh,
    Posix,
}

/// Comprise par tous les shells, sans effet, et reconnaissable dans la réponse.
pub const PROBE: &str = "echo vortex:$SHELL";

/// Écrit par le serveur une fois les réglages faits. Le texte tapé contient `\033`, jamais le vrai
/// caractère : son écho ne peut pas être pris pour la réponse.
pub const DONE: &[u8] = b"\x1b]7777;vortex\x07";

/// Une invite se termine presque toujours par l'un de ces signes.
const PROMPT_ENDS: [char; 6] = ['$', '#', '%', '>', '❯', '➜'];

/// `ls`, `grep`, `diff` et `ip` en couleurs, seulement s'ils les acceptent et n'ont pas déjà d'alias.
const COMMANDS: &str = r#"[ -n "$LS_COLORS" ] || eval "$(dircolors -b 2>/dev/null)"; export CLICOLOR=1; vortex_c() { alias "$1" >/dev/null 2>&1 || { "$@" >/dev/null 2>&1 </dev/null && alias "$1=$1 $2"; }; }; vortex_c ls --color=auto -d /; vortex_c grep --color=auto -c '' /etc/passwd; vortex_c diff --color=auto /dev/null /dev/null; vortex_c ip -color=auto link; unset -f vortex_c; "#;

/// L'invite garde sa forme : utilisateur en vert (rouge pour root), dossier en bleu. La fin de
/// l'invite est signalée par la séquence habituelle `OSC 133;B`, d'où l'interface colore la saisie.
const BASH: &str = r#"vortex_k=32; [ "$(id -u)" = 0 ] && vortex_k=31; case $PS1 in *'\e'*|*'\033'*|*'\['*|*$'\e'*) ;; *) for vortex_p in '\u' '\h'; do PS1=${PS1//"$vortex_p"/'\[\e[1;'$vortex_k'm\]'$vortex_p'\[\e[0m\]'}; done; for vortex_p in '\w' '\W'; do PS1=${PS1//"$vortex_p"/'\[\e[1;34m\]'$vortex_p'\[\e[0m\]'}; done;; esac; PS1=$PS1'\[\e]133;B\a\]'; unset vortex_k vortex_p; case $(history 1) in *vortex_c*) history -d "$(history 1 | { read -r n _; echo "$n"; })";; esac; "#;

const ZSH: &str = r#"vortex_k=green; [ "$(id -u)" = 0 ] && vortex_k=red; case $PS1 in *%F*|*'%{'*|*$'\e'*) ;; *) for vortex_p in %n %m; do vortex_r="%B%F{$vortex_k}$vortex_p%f%b"; PS1=${PS1//"$vortex_p"/$vortex_r}; done; for vortex_p in %~ %1~; do vortex_r="%B%F{blue}$vortex_p%f%b"; PS1=${PS1//"$vortex_p"/$vortex_r}; done;; esac; [ -n "$ZSH_HIGHLIGHT_VERSION" ] || PS1=$PS1$'%{\e]133;B\a%}'; unset vortex_k vortex_p vortex_r; "#;

impl Shell {
    pub fn from_probe(answer: &str) -> Option<Self> {
        let path = answer.lines().find_map(|line| line.trim().strip_prefix("vortex:/"))?;
        match path.rsplit('/').next()? {
            "bash" => Some(Self::Bash),
            "zsh" => Some(Self::Zsh),
            "sh" | "ash" | "dash" | "ksh" => Some(Self::Posix),
            _ => None,
        }
    }

    /// L'espace du début évite l'historique là où le shell est réglé pour cela.
    pub fn setup(self) -> String {
        let prompt = match self {
            Self::Bash => BASH,
            Self::Zsh => ZSH,
            Self::Posix => "",
        };
        format!(" {COMMANDS}{prompt}printf '\\033]7777;vortex\\007'\n")
    }
}

/// Le shell attend-il une commande ? Répond non au moindre doute, par exemple devant un menu ou un
/// programme plein écran lancé à la connexion.
pub fn at_prompt(output: &[u8]) -> bool {
    let text = String::from_utf8_lossy(output);
    if text.contains("\x1b[?1049h") {
        return false;
    }
    let line = plain(text.rsplit('\n').next().unwrap_or_default());
    line.trim_end().ends_with(PROMPT_ENDS)
}

/// Sans séquences d'échappement.
pub(super) fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\x1b' {
            if !c.is_control() {
                out.push(c);
            }
            continue;
        }
        match chars.next() {
            Some('[') => while chars.next().is_some_and(|c| !('@'..='~').contains(&c)) {},
            Some(']') => {
                while let Some(c) = chars.next() {
                    if c == '\x07' || (c == '\x1b' && chars.next_if_eq(&'\\').is_some()) {
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seuls_les_shells_connus_recoivent_les_reglages() {
        assert_eq!(Shell::from_probe("vortex:/bin/bash\n"), Some(Shell::Bash));
        assert_eq!(Shell::from_probe("Bienvenue\r\nvortex:/usr/bin/zsh\r\n"), Some(Shell::Zsh));
        assert_eq!(Shell::from_probe("vortex:/bin/ash"), Some(Shell::Posix));
        for other in
            ["vortex:/usr/bin/fish", "vortex:$SHELL", "vortex:/usr/sbin/nologin", "% Invalid input", ""]
        {
            assert_eq!(Shell::from_probe(other), None, "{other}");
        }
    }

    #[test]
    fn une_invite_se_reconnait_et_un_menu_non() {
        assert!(at_prompt(b"Bienvenue\r\nvortex@web:~$ "));
        assert!(at_prompt("\x1b]0;titre\x07\x1b[1;32mroot\x1b[0m:/# \x1b[?2004h".as_bytes()));
        assert!(!at_prompt(b"Votre choix : "));
        assert!(!at_prompt(b"Last login: hier\r\n"));
        assert!(!at_prompt(b"\x1b[?1049h menu $ "));
    }

    #[test]
    fn l_echo_des_reglages_n_est_pas_pris_pour_la_reponse() {
        for shell in [Shell::Bash, Shell::Zsh, Shell::Posix] {
            let setup = shell.setup();
            assert!(!setup.as_bytes().windows(DONE.len()).any(|part| part == DONE));
            assert_eq!(setup.matches('\n').count(), 1, "une seule ligne");
            // Limite d'une ligne tapée avant que le shell ne passe en saisie directe.
            assert!(setup.len() < 4000, "{}", setup.len());
        }
    }
}

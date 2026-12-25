//! Commandes de lecture, propres à chaque système. Un titre « :nom » précède chaque réponse.
//!
//! Elles sont données à `/bin/sh` entre apostrophes, seule forme que bash, zsh, fish et csh lisent de
//! la même façon. Elles ne contiennent donc ni apostrophe, ni barre oblique inverse, ni « ! ».

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum System {
    Linux,
    Mac,
    /// BSD, Solaris et autres : seulement ce que la norme POSIX garantit.
    Posix,
}

/// Reconnaît le système. Un serveur Windows ou un équipement réseau ne répond pas à cette question.
pub const PROBE: &str = "/bin/sh -c 'uname -s'";

const LINUX: &[&str] = &[
    "echo :system; uname -sr",
    "echo :cpu; grep ^cpu /proc/stat",
    "echo :memory; cat /proc/meminfo",
    "echo :load; cat /proc/loadavg",
    "echo :uptime; cat /proc/uptime",
    "echo :links; for i in /sys/class/net/*; do echo ${i##*/} $(cat $i/operstate); done",
    "echo :addresses; ip -o addr show",
    "echo :traffic; cat /proc/net/dev",
    // Disques locaux d'abord : un partage réseau injoignable bloquerait la commande.
    "echo :disks; df -kPl || df -kP",
];

const MAC: &[&str] = &[
    "echo :system; uname -sr",
    "echo :cores; sysctl -n hw.ncpu",
    "echo :top; top -l 2 -n 0 -s 1 | grep ^CPU",
    "echo :memsize; sysctl -n hw.memsize",
    "echo :vmstat; vm_stat",
    "echo :load; sysctl -n vm.loadavg",
    "echo :boot; sysctl -n kern.boottime; date +%s",
    "echo :netstat; netstat -ibn",
    "echo :disks; df -kPl",
];

const POSIX: &[&str] =
    &["echo :system; uname -sr", "echo :uptime-text; uptime", "echo :disks; df -kPl || df -kP"];

impl System {
    pub fn from_probe(answer: &str) -> Option<Self> {
        match answer.trim() {
            "" => None,
            "Linux" => Some(Self::Linux),
            "Darwin" => Some(Self::Mac),
            // Un shell inconnu répond par une phrase, pas par un seul mot.
            name if name.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)) => Some(Self::Posix),
            _ => None,
        }
    }

    pub fn commands(self) -> &'static [&'static str] {
        match self {
            Self::Linux => LINUX,
            Self::Mac => MAC,
            Self::Posix => POSIX,
        }
    }

    pub fn script(self) -> String {
        format!("/bin/sh -c 'LC_ALL=C; export LC_ALL; {}'", self.commands().join("; "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tous_les_shells_lisent_les_memes_commandes() {
        for system in [System::Linux, System::Mac, System::Posix] {
            for line in system.commands() {
                assert!(!line.contains(['\'', '\\', '!', '\n']), "{line}");
            }
        }
    }

    #[test]
    fn le_systeme_est_reconnu_sans_deviner() {
        assert_eq!(System::from_probe("Linux\n"), Some(System::Linux));
        assert_eq!(System::from_probe("Darwin\n"), Some(System::Mac));
        assert_eq!(System::from_probe("FreeBSD\n"), Some(System::Posix));
        assert_eq!(System::from_probe(""), None);
        assert_eq!(System::from_probe("% Unknown command or computer name"), None);
    }
}

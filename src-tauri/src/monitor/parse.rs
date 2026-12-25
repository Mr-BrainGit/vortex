//! Lecture des réponses. Tout vient du serveur : une ligne inattendue est ignorée.

use std::collections::HashMap;

use super::{Counters, Cpu, Disk, Reading, Usage};

const MAX_ITEMS: usize = 64;

impl Reading {
    pub fn parse(text: &str) -> Self {
        let mut parts: HashMap<&str, Vec<&str>> = HashMap::new();
        let mut title = "";
        for line in text.lines() {
            match line.strip_prefix(':') {
                Some(name) => title = name.trim(),
                None => parts.entry(title).or_default().push(line),
            }
        }
        let part = |name: &str| parts.get(name).map(Vec::as_slice).unwrap_or_default();
        let first = |name: &str| part(name).first().copied().unwrap_or_default();
        let (memory, swap) = memory(part("memory"));
        Self {
            system: first("system").chars().filter(|c| !c.is_control()).take(80).collect(),
            cpu: ticks(part("cpu")).or_else(|| top(part("top"))),
            cores: match part("cpu").iter().filter(|line| is_core(line)).count() {
                0 => first("cores").trim().parse().ok(),
                count => u32::try_from(count).ok(),
            },
            memory: memory.or_else(|| vm_stat(first("memsize"), part("vmstat"))),
            swap,
            load: load(first("load")).or_else(|| {
                let (_, text) = first("uptime-text").split_once("load average")?;
                load(text.split_once(':')?.1)
            }),
            uptime: first("uptime")
                .split_whitespace()
                .next()
                .and_then(|text| text.parse::<f64>().ok())
                .map(|seconds| seconds as u64)
                .or_else(|| boot(part("boot"))),
            disks: disks(part("disks")),
            interfaces: linux_interfaces(part("traffic"), part("links"), part("addresses"))
                .or_else(|| netstat(part("netstat"))),
        }
    }
}

fn is_core(line: &str) -> bool {
    line.strip_prefix("cpu").is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
}

/// `cpu  user nice system idle iowait irq softirq steal guest guest_nice`. Les deux derniers sont déjà
/// comptés dans `user` et `nice`.
fn ticks(lines: &[&str]) -> Option<Cpu> {
    let line = lines.iter().find_map(|line| line.strip_prefix("cpu "))?;
    let values: Vec<u64> =
        line.split_whitespace().take(8).map(|text| text.parse().ok()).collect::<Option<_>>()?;
    if values.len() < 4 {
        return None;
    }
    let total: u64 = values.iter().sum();
    let idle = values[3] + values.get(4).copied().unwrap_or(0);
    Some(Cpu::Ticks { busy: total - idle, total })
}

/// La première mesure de `top` couvre tout depuis le démarrage : seule la dernière compte.
fn top(lines: &[&str]) -> Option<Cpu> {
    let line = lines.last()?.strip_prefix("CPU usage:")?;
    let idle = line.split(',').find_map(|part| part.trim().strip_suffix("% idle"))?;
    let idle: f64 = idle.trim().parse().ok()?;
    (0.0..=100.0).contains(&idle).then_some(Cpu::Percent(100.0 - idle))
}

fn memory(lines: &[&str]) -> (Option<Usage>, Option<Usage>) {
    let values: HashMap<&str, u64> = lines
        .iter()
        .filter_map(|line| {
            let (name, value) = line.split_once(':')?;
            let kib: u64 = value.split_whitespace().next()?.parse().ok()?;
            Some((name.trim(), kib.checked_mul(1024)?))
        })
        .collect();
    let get = |name: &str| values.get(name).copied();
    let usage = |total: Option<u64>, free: Option<u64>| {
        let (total, free) = (total.filter(|total| *total > 0)?, free?);
        Some(Usage { used: total.saturating_sub(free), total })
    };
    // Les noyaux d'avant 2014 n'ont pas `MemAvailable`.
    let available = get("MemAvailable")
        .or_else(|| Some(get("MemFree")? + get("Buffers").unwrap_or(0) + get("Cached").unwrap_or(0)));
    (usage(get("MemTotal"), available), usage(get("SwapTotal"), get("SwapFree")))
}

/// Même calcul que le Moniteur d'activité : applications, mémoire câblée et mémoire compressée.
fn vm_stat(total: &str, lines: &[&str]) -> Option<Usage> {
    let total: u64 = total.trim().parse().ok()?;
    let (_, size) = lines.first()?.split_once("page size of ")?;
    let page: u64 = size.split_whitespace().next()?.parse().ok()?;
    let pages = |name: &str| {
        let value = lines.iter().find_map(|line| line.strip_prefix(name)?.strip_prefix(':'))?;
        value.trim().trim_end_matches('.').parse::<u64>().ok()
    };
    let used = pages("Anonymous pages")?.saturating_sub(pages("Pages purgeable")?)
        + pages("Pages wired down")?
        + pages("Pages occupied by compressor")?;
    Some(Usage { used: used.checked_mul(page)?.min(total), total })
}

/// « 0.42 0.31 0.28 », « { 1.2 1.1 1.0 } » ou « 0.42, 0.31, 0.28 ».
fn load(text: &str) -> Option<[f64; 3]> {
    let mut values = text
        .split(|c: char| c.is_whitespace() || matches!(c, ',' | '{' | '}'))
        .filter(|text| !text.is_empty())
        .map_while(|text| text.parse::<f64>().ok().filter(|value| value.is_finite()));
    Some([values.next()?, values.next()?, values.next()?])
}

/// « { sec = 1766650000, usec = 0 } … », puis l'heure du serveur : l'horloge d'ici peut différer.
fn boot(lines: &[&str]) -> Option<u64> {
    let [boot, now] = lines else { return None };
    let (_, seconds) = boot.split_once("sec = ")?;
    let boot: u64 = seconds.split(',').next()?.trim().parse().ok()?;
    now.trim().parse::<u64>().ok()?.checked_sub(boot)
}

/// Systèmes de fichiers sans disque derrière eux. `overlay` reste : c'est la racine d'un conteneur.
const VIRTUAL: &[&str] =
    &["tmpfs", "devtmpfs", "devfs", "udev", "shm", "none", "efivarfs", "squashfs", "map"];

fn disks(lines: &[&str]) -> Option<Vec<Disk>> {
    let mut seen: Vec<(&str, u64)> = Vec::new();
    let mut disks = Vec::new();
    for line in lines.iter().skip(1) {
        let words: Vec<&str> = line.split_whitespace().collect();
        // Le nom du périphérique ou du dossier peut contenir des espaces : la colonne « % » sert de repère.
        let Some(percent) = words.iter().position(|word| word.ends_with('%')).filter(|index| *index >= 4)
        else {
            continue;
        };
        let number = |index: usize| words[index].parse::<u64>().ok()?.checked_mul(1024);
        let (Some(total), Some(used)) = (number(percent - 3), number(percent - 2)) else { continue };
        let mount = words[percent + 1..].join(" ");
        let device = words[0];
        // Volumes internes de macOS, sauf celui des données.
        let internal = mount.starts_with("/System/Volumes/") && mount != "/System/Volumes/Data";
        if total == 0
            || mount.is_empty()
            || VIRTUAL.contains(&device)
            || device.starts_with("/dev/loop")
            || internal
        {
            continue;
        }
        if mount.starts_with("/snap/") || seen.contains(&(device, total)) {
            continue;
        }
        seen.push((device, total));
        disks.push(Disk { mount, usage: Usage { used: used.min(total), total } });
    }
    // Sur un Mac, « / » ne contient que le système : les fichiers sont dans le volume de données.
    if let Some(data) = disks.iter().position(|disk| disk.mount == "/System/Volumes/Data") {
        disks[data].mount = "/".into();
        let data = disks.remove(data);
        disks.retain(|disk| disk.mount != "/");
        disks.insert(0, data);
    }
    disks.truncate(MAX_ITEMS);
    (!disks.is_empty()).then_some(disks)
}

fn linux_interfaces(traffic: &[&str], links: &[&str], addresses: &[&str]) -> Option<Vec<Counters>> {
    let state = |name: &str| {
        let line = links.iter().find_map(|line| line.strip_prefix(name)?.strip_prefix(' '))?;
        match line.trim() {
            "up" => Some(true),
            "down" | "lowerlayerdown" | "notpresent" => Some(false),
            // Un tunnel ne connaît pas toujours son état.
            _ => None,
        }
    };
    let interfaces: Vec<Counters> = traffic
        .iter()
        .filter_map(|line| {
            let (name, values) = line.split_once(':')?;
            let name = name.trim();
            let values: Vec<&str> = values.split_whitespace().collect();
            let (received, sent) = (values.first()?.parse().ok()?, values.get(8)?.parse().ok()?);
            let addresses = addresses.iter().filter_map(|line| {
                let mut words = line.split_whitespace().skip(1);
                let owner = words.next()?.trim_end_matches(':');
                let family = words.next()?;
                (owner == name && matches!(family, "inet" | "inet6")).then(|| words.next())?.map(bare)
            });
            Some(Counters {
                name: name.into(),
                up: state(name),
                addresses: addresses.take(8).collect(),
                received,
                sent,
            })
        })
        .filter(|interface| interface.name != "lo")
        .take(MAX_ITEMS)
        .collect();
    (!interfaces.is_empty()).then_some(interfaces)
}

/// Sans la longueur du préfixe.
fn bare(address: &str) -> String {
    address.split('/').next().unwrap_or_default().to_owned()
}

/// Une ligne « <Link#…> » par interface pour les octets, puis une ligne par adresse.
fn netstat(lines: &[&str]) -> Option<Vec<Counters>> {
    let mut interfaces: Vec<Counters> = Vec::new();
    for line in lines.iter().skip(1) {
        let words: Vec<&str> = line.split_whitespace().collect();
        let [name, _, network, ..] = words[..] else { continue };
        if network.starts_with("<Link#") && words.len() >= 10 {
            // Ipkts Ierrs Ibytes Opkts Oerrs Obytes Coll, comptés depuis la fin : l'adresse MAC peut manquer.
            let number = |back: usize| words[words.len() - back].parse::<u64>().ok();
            if let (Some(received), Some(sent)) = (number(5), number(2)) {
                interfaces.push(Counters {
                    name: name.trim_end_matches('*').into(),
                    // Un astérisque marque une interface éteinte.
                    up: name.ends_with('*').then_some(false),
                    addresses: Vec::new(),
                    received,
                    sent,
                });
            }
        } else if let Some(address) = words.get(3)
            && let Some(interface) = interfaces.iter_mut().find(|known| known.name == name)
        {
            let address = address.split('%').next().unwrap_or(address);
            if address.parse::<std::net::IpAddr>().is_ok() && interface.addresses.len() < 8 {
                interface.addresses.push(address.to_owned());
            }
        }
    }
    // Un Mac déclare une vingtaine d'interfaces internes, sans adresse ni trafic.
    interfaces.retain(|interface| !interface.name.starts_with("lo") && !interface.addresses.is_empty());
    interfaces.truncate(MAX_ITEMS);
    (!interfaces.is_empty()).then_some(interfaces)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GIB: u64 = 1024 * 1024 * 1024;

    #[test]
    fn un_serveur_linux_est_lu_en_entier() {
        let reading = Reading::parse(
            ":system\nLinux 6.12.4\n:cpu\ncpu  100 0 50 800 50 0 0 0 0 0\ncpu0 50 0 25 400 25 0 0 0 0 0\n\
             cpu1 50 0 25 400 25 0 0 0 0 0\n:memory\nMemTotal:  33554432 kB\nMemFree: 1000 kB\n\
             MemAvailable:   16777216 kB\nSwapTotal: 0 kB\nSwapFree: 0 kB\n:load\n0.61 0.54 0.49 1/312 4242\n\
             :uptime\n18316800.55 100.0\n:links\neth0 up\nlo unknown\nwg0 unknown\n\
             :addresses\n2: eth0    inet 192.0.2.11/24 brd 192.0.2.255 scope global eth0\n\
             2: eth0    inet6 2001:db8::b/64 scope global\n\
             :traffic\nInter-|   Receive  |  Transmit\n face |bytes packets|bytes\n\
             \x20   lo: 1 1 0 0 0 0 0 0 1 1 0 0 0 0 0 0\n\
             \x20 eth0: 5000 10 0 0 0 0 0 0 7000 12 0 0 0 0 0 0\n\
             \x20  wg0:12 1 0 0 0 0 0 0 34 1 0 0 0 0 0 0\n\
             :disks\nFilesystem 1024-blocks Used Available Capacity Mounted on\n\
             /dev/sda1 102760448 56623104 46137344 56% /\ntmpfs 100 0 100 0% /run\n\
             /dev/loop3 100 100 0 100% /snap/core/1\n/dev/sdb1 1048576 1024 1047552 1% /mnt/mes données\n",
        );
        assert_eq!(reading.system, "Linux 6.12.4");
        assert_eq!(reading.cpu, Some(Cpu::Ticks { busy: 150, total: 1000 }));
        assert_eq!(reading.cores, Some(2));
        assert_eq!(reading.memory, Some(Usage { used: 16 * GIB, total: 32 * GIB }));
        assert_eq!(reading.swap, None);
        assert_eq!(reading.load, Some([0.61, 0.54, 0.49]));
        assert_eq!(reading.uptime, Some(212 * 86_400));
        let disks = reading.disks.unwrap();
        assert_eq!(
            disks.iter().map(|disk| disk.mount.as_str()).collect::<Vec<_>>(),
            ["/", "/mnt/mes données"]
        );
        assert_eq!(disks[0].usage, Usage { used: 54 * GIB, total: 98 * GIB });
        let interfaces = reading.interfaces.unwrap();
        assert_eq!(interfaces.len(), 2);
        assert_eq!(interfaces[0].addresses, ["192.0.2.11", "2001:db8::b"]);
        assert_eq!((interfaces[0].up, interfaces[0].received, interfaces[0].sent), (Some(true), 5000, 7000));
        assert_eq!(interfaces[1].up, None);
    }

    #[test]
    fn un_mac_est_lu_avec_ses_propres_commandes() {
        let reading = Reading::parse(
            ":system\nDarwin 25.0.0\n:cores\n10\n:top\nCPU usage: 50.0% user, 10.0% sys, 40.0% idle\n\
             CPU usage: 3.0% user, 7.0% sys, 90.0% idle\n:memsize\n17179869184\n\
             :vmstat\nMach Virtual Memory Statistics: (page size of 16384 bytes)\nPages free: 100.\n\
             Pages wired down:                        65536.\nPages purgeable:                         65536.\n\
             Anonymous pages:                        196608.\nPages occupied by compressor:            65536.\n\
             :load\n{ 1.21 1.35 1.40 }\n:boot\n{ sec = 1000, usec = 5 } Thu Jan  1 01:16:40 1970\n4600\n\
             :netstat\nName Mtu Network Address Ipkts Ierrs Ibytes Opkts Oerrs Obytes Coll\n\
             lo0 16384 <Link#1> 10 0 100 10 0 100 0\nlo0 16384 127 127.0.0.1 10 - 100 10 - 100 -\n\
             en0 1500 <Link#4> 00:00:5e:00:53:01 10 0 5000 11 0 6000 0\n\
             en0 1500 192.0.2 192.0.2.8 10 - 5000 11 - 6000 -\nawdl0* 1500 <Link#9> 0 0 0 0 0 0 0\n\
             :disks\nFilesystem 1024-blocks Used Available Capacity Mounted on\n\
             /dev/disk3s1s1 1000 100 400 20% /\n/dev/disk3s6 1000 5 400 2% /System/Volumes/VM\n\
             /dev/disk3s5 1000 500 400 56% /System/Volumes/Data\n",
        );
        assert_eq!(reading.cpu, Some(Cpu::Percent(10.0)));
        assert_eq!(reading.cores, Some(10));
        assert_eq!(reading.memory, Some(Usage { used: 4 * GIB, total: 16 * GIB }));
        assert_eq!(reading.load, Some([1.21, 1.35, 1.40]));
        assert_eq!(reading.uptime, Some(3600));
        let disks = reading.disks.unwrap();
        assert_eq!((disks.len(), disks[0].mount.as_str(), disks[0].usage.used), (1, "/", 500 * 1024));
        let interfaces = reading.interfaces.unwrap();
        assert_eq!(interfaces.len(), 1);
        assert_eq!((interfaces[0].received, interfaces[0].sent), (5000, 6000));
        assert_eq!(interfaces[0].addresses, ["192.0.2.8"]);
    }

    #[test]
    fn ce_qui_manque_reste_absent() {
        assert_eq!(Reading::parse(""), Reading::default());
        let reading = Reading::parse(
            ":system\nFreeBSD 14.2\n:uptime-text\n 2:27PM  up 3 days, 1 user, load averages: 0.42, 0.31, 0.28\n\
             :disks\ndf: erreur\n",
        );
        assert_eq!(reading.load, Some([0.42, 0.31, 0.28]));
        assert_eq!((reading.cpu, reading.memory, reading.uptime), (None, None, None));
        assert!(reading.disks.is_none() && reading.interfaces.is_none());
    }

    #[test]
    fn une_reponse_absurde_n_interrompt_rien() {
        let reading = Reading::parse(
            ":cpu\ncpu 1 2\n:memory\nMemTotal: 99999999999999999999 kB\nMemTotal: 0 kB\n:load\nnan nan nan\n\
             :uptime\n-\n:traffic\neth0:\n:disks\nx\n/dev/a 10 % /\n:boot\n{ sec = 9 }\n",
        );
        assert_eq!(reading, Reading::default());
    }

    #[test]
    fn une_reponse_abimee_ne_fait_rien_planter() {
        let sample = ":system\nLinux 6\n:cpu\ncpu  100 0 50 800 50\ncpu0 1 2 3 4 5\n:memory\nMemTotal: 33 kB\nMemAvailable: 1 kB\n\
                      :load\n0.6 0.5 0.4 1/3 4\n:uptime\n1.5 1.0\n:links\neth0 up\n:addresses\n2: eth0 inet 192.0.2.1/24\n\
                      :traffic\n a\n b\n eth0: 1 2 3 4 5 6 7 8 9 10\n:disks\nF 1024 U A C M\n/dev/a 10 5 5 50% /\n";
        let mac = ":system\nDarwin 25\n:top\nCPU usage: 3.0% user, 7.0% sys, 90.0% idle\n:memsize\n17\n:vmstat\n\
                   (page size of 16384 bytes)\nPages wired down: 6.\n:boot\n{ sec = 1000, usec = 5 }\n4600\n\
                   :netstat\nName\nen0 1500 <Link#4> a:b 1 0 100 1 0 100 0\nen0 1500 192 192.0.2.1 1 - 1 1 - 1 -\n";
        crate::hostile::feed(sample, |text| drop(Reading::parse(text)));
        crate::hostile::feed(mac, |text| drop(Reading::parse(text)));
    }
}

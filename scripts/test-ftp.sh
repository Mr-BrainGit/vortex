#!/bin/sh
# Fichiers par FTP et FTPS, contre trois vrais serveurs jetables dans Docker : vsftpd, ProFTPD et Pure-FTPd.
# Les deux premiers exigent la reprise de la session TLS. Rien n'est exposé hors de la machine.
set -eu
cd "$(dirname "$0")/../src-tauri"
port="${1:-22830}"
data=$((port + 10))
name="vortex-test-ftp-$$"
trap 'docker rm -f "$name" >/dev/null 2>&1 || true' EXIT INT TERM

docker run -d --rm --name "$name" --cap-add SYS_NICE --cap-add DAC_READ_SEARCH -e DATA="$data" \
  -p "127.0.0.1:$port-$((port + 2)):2101-2103" -p "127.0.0.1:$data-$((data + 29)):$data-$((data + 29))" \
  debian:stable-slim sh -c '
    set -e
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -qq
    apt-get install -y -qq vsftpd openssl >/dev/null 2>&1
    # Debian refuse deux serveurs FTP ensemble : les autres sont seulement dépaquetés, avec leurs bibliothèques.
    others="proftpd-core proftpd-mod-crypto pure-ftpd pure-ftpd-common"
    apt-get install -y -qq $(apt-cache depends $others | sed -n "s/^  Depends: \(lib[^ ]*\)$/\1/p" | sort -u) >/dev/null 2>&1
    mkdir /tmp/paquets && cd /tmp/paquets && apt-get download -qq $others >/dev/null 2>&1
    for package in *.deb; do dpkg -x "$package" /; done
    ldconfig
    useradd -m -s /bin/bash vortex && echo vortex:essai-vortex | chpasswd
    openssl req -x509 -newkey rsa:2048 -nodes -days 2 -subj /CN=essai -keyout /etc/cle.pem -out /etc/cert.pem 2>/dev/null
    cat /etc/cle.pem /etc/cert.pem > /etc/ssl/private/pure-ftpd.pem
    chmod 600 /etc/cle.pem /etc/ssl/private/pure-ftpd.pem
    mkdir -p /var/run/vsftpd/empty /run/proftpd
    cat > /etc/vsftpd.conf <<FIN
listen=YES
listen_port=2101
anonymous_enable=NO
local_enable=YES
write_enable=YES
local_umask=022
seccomp_sandbox=NO
ssl_enable=YES
force_local_logins_ssl=NO
force_local_data_ssl=NO
require_ssl_reuse=YES
rsa_cert_file=/etc/cert.pem
rsa_private_key_file=/etc/cle.pem
pasv_min_port=$DATA
pasv_max_port=$((DATA + 9))
FIN
    cat > /etc/proftpd.conf <<FIN
ServerName essai
ServerType standalone
Port 2102
UseIPv6 off
User nobody
Group nogroup
RequireValidShell off
PassivePorts $((DATA + 10)) $((DATA + 19))
LoadModule mod_ls.c
LoadModule mod_xfer.c
LoadModule mod_tls.c
TLSEngine on
TLSRequired off
TLSRSACertificateFile /etc/cert.pem
TLSRSACertificateKeyFile /etc/cle.pem
MaxClientsPerHost 3
FIN
    /usr/sbin/vsftpd /etc/vsftpd.conf &
    /usr/sbin/proftpd -c /etc/proftpd.conf
    /usr/sbin/pure-ftpd -S 2103 -B -E -j -l unix -Y 1 -p $((DATA + 20)):$((DATA + 29))
    echo PRET
    sleep 1200' >/dev/null

echo "Préparation des serveurs…"
until docker logs "$name" 2>&1 | grep -q PRET; do
  docker inspect "$name" >/dev/null 2>&1 || { echo "Les serveurs ne démarrent pas." >&2; exit 1; }
  sleep 1
done
VORTEX_TEST_FTP="$port" VORTEX_TEST_BOX="$name" cargo test --lib -- --ignored --nocapture vrais_serveurs_ftp

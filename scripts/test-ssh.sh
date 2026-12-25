#!/bin/sh
# Tests qui demandent un compte avec mot de passe : ils utilisent un serveur OpenSSH jetable dans Docker.
# Trois ports : mot de passe, questions du serveur, algorithmes anciens. Rien n'est exposé hors de la machine.
set -eu
cd "$(dirname "$0")/../src-tauri"
port="${1:-22820}"
name="vortex-test-ssh-$$"
trap 'docker rm -f "$name" >/dev/null 2>&1 || true' EXIT INT TERM

docker run -d --rm --name "$name" \
  -p "127.0.0.1:$port:2201" -p "127.0.0.1:$((port + 1)):2202" -p "127.0.0.1:$((port + 2)):2203" \
  debian:stable-slim sh -c '
    set -e
    apt-get update -qq && apt-get install -y -qq openssh-server zsh fish sudo locales >/dev/null 2>&1
    useradd -m -s /bin/sh vortex && echo vortex:essai-vortex | chpasswd
    sed -i "s/# fr_FR.UTF-8/fr_FR.UTF-8/" /etc/locale.gen && locale-gen >/dev/null
    useradd -m -s /bin/bash -G sudo admin && echo admin:essai-vortex | chpasswd
    for shell in bash zsh sh fish style menu; do
      program="$shell"
      case "$shell" in style|menu) program=bash;; esac
      useradd -m -s "$(command -v "$program")" "avec-$shell"
      echo "avec-$shell:essai-vortex" | chpasswd
    done
    # Un compte neuf sans réglage, un autre avec sa propre invite, un dernier qui ouvre un menu.
    rm -f /home/avec-bash/.bashrc; touch /home/avec-zsh/.zshrc
    cat > /home/avec-style/.bashrc <<\FIN
PS1="\[\e[35m\]perso\[\e[0m\] \$ "
FIN
    cat > /home/avec-menu/.bashrc <<\FIN
case $- in *i*) read -r -p "Votre choix : " c; echo "choix=$c.";; esac
FIN
    mkdir -p /run/sshd
    common="-o UsePAM=yes -o PubkeyAuthentication=no"
    /usr/sbin/sshd -p 2201 $common -o PasswordAuthentication=yes -o KbdInteractiveAuthentication=no
    /usr/sbin/sshd -p 2202 $common -o PasswordAuthentication=no -o KbdInteractiveAuthentication=yes
    /usr/sbin/sshd -p 2203 $common -o PasswordAuthentication=yes -o KbdInteractiveAuthentication=no \
      -o KexAlgorithms=diffie-hellman-group14-sha1 -o Ciphers=aes256-cbc -o MACs=hmac-sha1 \
      -o HostKeyAlgorithms=ssh-rsa
    echo PRET
    sleep 1200' >/dev/null

echo "Préparation du serveur…"
until docker logs "$name" 2>&1 | grep -q PRET; do
  docker inspect "$name" >/dev/null 2>&1 || { echo "Le serveur ne démarre pas." >&2; exit 1; }
  sleep 1
done
VORTEX_TEST_SSH="127.0.0.1:$port" cargo test --lib -- --ignored --nocapture les_mots_de_passe les_couleurs le_coffre

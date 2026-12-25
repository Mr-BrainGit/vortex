#!/bin/sh
# Écran distant contre TigerVNC, dans un conteneur jetable : mot de passe seul, TLS, puis TLS avec un compte.
# Rien n'est exposé hors de la machine. `garder` laisse les écrans ouverts pour un essai à la main.
set -eu
cd "$(dirname "$0")/../src-tauri"
port="${1:-22870}"
name="vortex-test-vnc-$$"
trap 'docker rm -f "$name" >/dev/null 2>&1 || true' EXIT INT TERM

docker run -d --rm --name "$name" -p "127.0.0.1:$port-$((port + 2)):2201-2203" debian:stable-slim sh -c '
    set -e
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -qq
    apt-get install -y -qq tigervnc-standalone-server tigervnc-tools openssl xterm x11-apps openbox >/dev/null 2>&1
    useradd -m -s /bin/bash vortex && echo vortex:essai | chpasswd
    openssl req -x509 -newkey rsa:2048 -nodes -days 2 -subj /CN=essai -keyout /etc/cle.pem -out /etc/cert.pem 2>/dev/null
    printf essai | vncpasswd -f > /etc/vnc.pass
    common="-geometry 1024x700 -desktop essai-vortex -AlwaysShared"
    tls="-X509Cert /etc/cert.pem -X509Key /etc/cle.pem"
    Xvnc :1 $common -rfbport 2201 -PasswordFile /etc/vnc.pass -SecurityTypes TLSVnc,VncAuth 2>/tmp/x1.log &
    Xvnc :2 $common $tls -rfbport 2202 -PasswordFile /etc/vnc.pass -SecurityTypes X509Vnc 2>/dev/null &
    Xvnc :3 $common $tls -rfbport 2203 -SecurityTypes X509Plain -PlainUsers vortex -pam_service login 2>/dev/null &
    sleep 3
    for screen in 1 2 3; do
      DISPLAY=:$screen openbox 2>/dev/null &
      DISPLAY=:$screen xterm -geometry 80x24+40+60 &
      DISPLAY=:$screen xclock -geometry 160x160+700+80 &
    done
    echo PRET
    sleep 3600' >/dev/null

echo "Préparation des écrans…"
until docker logs "$name" 2>&1 | grep -q PRET; do
  docker inspect "$name" >/dev/null 2>&1 || { echo "Le serveur ne démarre pas." >&2; exit 1; }
  sleep 1
done
if [ "${2:-}" = garder ]; then
  echo "Ports $port à $((port + 2)), mot de passe « essai », compte « vortex ». Ctrl+C pour finir."
  docker wait "$name" >/dev/null
fi
VORTEX_TEST_VNC="$port" cargo test --lib -- --ignored --nocapture vrai_serveur_vnc

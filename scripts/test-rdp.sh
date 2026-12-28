#!/bin/sh
# Bureau à distance contre xrdp et FreeRDP, dans un conteneur jetable. Rien n'est exposé hors de la machine.
# VORTEX_IMAGE_RDP=debian:bookworm-slim essaie un ancien xrdp, dont la clé de licence ressemble à celle de WALLIX.
# `garder` laisse les serveurs ouverts pour un essai à la main. VORTEX_IMAGE_RDP : image déjà préparée.
set -eu
cd "$(dirname "$0")"
port="${1:-23890}"
name="vortex-test-rdp-$$"
trap 'docker rm -f "$name" >/dev/null 2>&1 || true' EXIT INT TERM

docker run -d --rm --name "$name" --shm-size 256m -p "127.0.0.1:$port-$((port + 1)):2301-2302" \
  -v "$PWD/serveur-rdp.sh:/serveur.sh:ro" "${VORTEX_IMAGE_RDP:-debian:trixie-slim}" sh /serveur.sh >/dev/null

echo "Préparation des serveurs…"
until docker logs "$name" 2>&1 | grep -q PRET; do
  docker inspect "$name" >/dev/null 2>&1 || { echo "Le serveur ne démarre pas." >&2; exit 1; }
  sleep 1
done
if [ "${2:-}" = garder ]; then
  echo "Ports $port (TLS) et $((port + 1)) (NLA), compte « vortex », mot de passe « essai ». Ctrl+C pour finir."
  docker wait "$name" >/dev/null
fi
essais=vrai_serveur_rdp
if docker logs "$name" 2>&1 | grep -q 'SANS FREERDP'; then
  essais=vrai_serveur_rdp_avec_tls
  export VORTEX_TEST_RDP_ANCIEN=1
fi
cd ../src-tauri
VORTEX_TEST_RDP="$port" cargo test --lib -- --ignored --nocapture "$essais"

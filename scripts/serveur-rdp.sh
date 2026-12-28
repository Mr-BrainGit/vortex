#!/bin/sh
# Lancé par test-rdp.sh dans le conteneur : xrdp (TLS, port 2301) et FreeRDP (identification préalable, port 2302).
set -e
if ! command -v xrdp >/dev/null; then
  export DEBIAN_FRONTEND=noninteractive
  apt-get update -qq
  apt-get install -y -qq --no-install-recommends xrdp xorgxrdp xterm x11-apps x11-xserver-utils xauth xclip openssl \
    xvfb dbus-x11 procps >/dev/null 2>&1
  apt-get install -y -qq --no-install-recommends freerdp3-shadow-x11 winpr3-utils >/dev/null 2>&1 || true
fi
useradd -m -s /bin/bash vortex && echo vortex:essai | chpasswd

openssl req -x509 -newkey rsa:2048 -nodes -days 2 -subj /CN=essai -keyout /etc/cle.pem -out /etc/cert.pem 2>/dev/null
chmod 644 /etc/cle.pem
sed -i -e 's/^port=3389/port=2301/' -e 's#^certificate=.*#certificate=/etc/cert.pem#' \
  -e 's#^key_file=.*#key_file=/etc/cle.pem#' -e 's/^security_layer=.*/security_layer=tls/' /etc/xrdp/xrdp.ini
printf 'allowed_users=anybody\nneeds_root_rights=no\n' > /etc/X11/Xwrapper.config

# Chaque ligne tapée est copiée : le test vérifie ainsi le clavier et le presse-papiers d'un coup.
cat > /etc/xrdp/startwm.sh <<'FIN'
#!/bin/bash
export LC_ALL=C.UTF-8
# Sans gestionnaire de fenêtres, la touche va à la fenêtre placée sous la souris.
exec xterm -geometry 220x70+0+0 -e bash -c 'while read -r ligne; do
  if [ "$ligne" = colle ]; then ligne="recu $(xclip -o -selection clipboard)"; fi
  printf %s "$ligne" | xclip -i -selection clipboard
done'
FIN
chmod +x /etc/xrdp/startwm.sh
mkdir -p /run/dbus /var/run/xrdp && dbus-daemon --system --fork 2>/dev/null || true
xrdp-sesman >/tmp/sesman.log 2>&1
xrdp >/tmp/xrdp.log 2>&1

# Debian 12 n'a pas ce serveur, seulement un ancien xrdp.
if ! command -v freerdp-shadow-cli3 >/dev/null; then
  sleep 3
  echo PRET SANS FREERDP
  exec sleep 3600
fi
winpr-hash3 -u vortex -p essai -f sam > /etc/sam
Xvfb :9 -s 0 -noreset -screen 0 1024x700x24 2>/dev/null &
sleep 2
DISPLAY=:9 xsetroot -solid '#3366cc'
DISPLAY=:9 xclock -geometry 160x160+700+80 &
DISPLAY=:9 xterm -geometry 80x24+40+60 &
DISPLAY=:9 freerdp-shadow-cli3 /port:2302 /sam-file:/etc/sam /sec:nla >/tmp/shadow.log 2>&1 &
sleep 3
echo PRET
sleep 3600

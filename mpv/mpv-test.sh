#!/bin/bash
# Phase 0: play a URL with mpv on the TV (tty1), controlled over IPC.
#   mpv-test.sh play <url> [extra mpv options...]   (stops Kodi)
#   mpv-test.sh cmd '<json>'                        e.g. '{"command":["seek",30]}'
#   mpv-test.sh get <property>                      e.g. hwdec-current, frame-drop-count
#   mpv-test.sh stop                                (stops mpv, starts Kodi)
SOCK=/tmp/mpv.sock
LOG=/tmp/mpv-test.log
case "$1" in
play)
  URL=$2; shift 2
  sudo systemctl stop kodi.service mpv-test.service 2>/dev/null
  sudo systemctl reset-failed mpv-test.service 2>/dev/null
  sudo systemd-run --unit=mpv-test --collect \
    -p User=raspi -p Group=raspi -p SupplementaryGroups="video render audio input" \
    -p PAMName=login -p TTYPath=/dev/tty1 -p StandardInput=tty -p StandardOutput=truncate:$LOG -p StandardError=file:$LOG \
    -p "Conflicts=getty@tty1.service kodi.service" \
    /usr/bin/mpv --input-ipc-server=$SOCK --fs --ao=alsa --msg-level=all=info,vd=v,vo=v \
      --input-gamepad=yes --osd-level=1 --cache=yes --demuxer-max-bytes=50MiB --demuxer-max-back-bytes=20MiB \
      "$@" "$URL"
  echo "started"
  ;;
cmd) echo "$2" | socat - $SOCK ;;
get) echo "{\"command\":[\"get_property\",\"$2\"]}" | socat - $SOCK ;;
stop)
  echo '{"command":["quit"]}' | socat - $SOCK 2>/dev/null
  sudo systemctl stop mpv-test.service 2>/dev/null
  sudo systemctl start kodi.service; echo "Kodi started"
  ;;
*) sed -n 2,7p "$0" ;;
esac

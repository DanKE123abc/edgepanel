#!/bin/bash
set -eu
cd "$(dirname "$0")"
install -Dm644 backup.py /usr/local/lib/edgepanel/backup.py
install -m644 edgepanel-backup.{service,timer} /etc/systemd/system/
install -d /etc/systemd/journald.conf.d
printf '[Journal]\nSystemMaxUse=48M\nRuntimeMaxUse=16M\n' >/etc/systemd/journald.conf.d/edgepanel.conf
systemctl daemon-reload
systemctl restart systemd-journald
systemctl enable --now edgepanel-backup.timer
systemctl start edgepanel-backup.service

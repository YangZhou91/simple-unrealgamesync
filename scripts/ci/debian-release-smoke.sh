#!/usr/bin/env bash
set -euo pipefail
set -euo pipefail
E=/tmp/simpleugs-desktop-evidence
mkdir -p "$E"
git rev-parse HEAD > "$E/source-head.txt"
cat /etc/os-release > "$E/os-release.txt"
set -- src-tauri/target/release/bundle/deb/*.deb
test "$#" -eq 1
deb="$(realpath "$1")"
test -f "$deb"
sha256sum "$deb" | tee "$E/package.sha256"
dpkg-deb --info "$deb" | tee "$E/package-info.txt"
test "$(dpkg-deb -f "$deb" Package)" = simple-unreal-game-sync
test "$(dpkg-deb -f "$deb" Version)" = "$EXPECTED_VERSION"
test "$(dpkg-deb -f "$deb" Architecture)" = amd64
apt-get install -y "$deb"
dpkg-query -W -f='${Status}\n' simple-unreal-game-sync | tee "$E/package-installed.txt"
grep -Fx 'install ok installed' "$E/package-installed.txt"
dpkg -L simple-unreal-game-sync | tee "$E/package-files.txt"
bin="$(grep -E '^/usr/bin/[^/]+$' "$E/package-files.txt" | head -1)"
test -x "$bin"
ldd "$bin" | tee "$E/package-ldd.txt"
! grep -q 'not found' "$E/package-ldd.txt"
printf '%s\n' "$bin" > "$E/executable.txt"
set -euo pipefail
E=/tmp/simpleugs-desktop-evidence
useradd -m -s /bin/bash desktoptest
install -d -m 0700 -o desktoptest -g desktoptest /tmp/simpleugs-desktop-runtime
chown -R desktoptest:desktoptest "$E"
cat > /tmp/simpleugs-run-desktop.sh <<'SMOKE'
#!/bin/bash
set -euo pipefail
E=/tmp/simpleugs-desktop-evidence
cd "$HOME"
bin="$(cat "$E/executable.txt")"
openbox >"$E/window-manager.log" 2>&1 &
wm=$!
app=""
cleanup() {
  if [ -n "$app" ]; then kill "$app" 2>/dev/null || true; wait "$app" 2>/dev/null || true; fi
  kill "$wm" 2>/dev/null || true
  wait "$wm" 2>/dev/null || true
}
trap cleanup EXIT
xdpyinfo > "$E/display.txt"
"$bin" >"$E/application.log" 2>&1 &
app=$!
printf 'app_pid=%s\n' "$app" > "$E/process.txt"
wid=""
for n in $(seq 1 60); do
  kill -0 "$app" || { echo 'Installed application exited before showing a window'; exit 1; }
  wid="$(xdotool search --onlyvisible --name '^Simple UnrealGameSync$' 2>/dev/null | head -1 || true)"
  if [ -n "$wid" ]; then break; fi
  sleep 1
done
test -n "$wid"
printf 'window_id=%s\n' "$wid" >> "$E/process.txt"
xwininfo -id "$wid" > "$E/window-info.txt"
grep -q 'Map State: IsViewable' "$E/window-info.txt"
xdotool windowactivate --sync "$wid"
# Require actual rendered app text, not merely a live process/blank window.
rendered=0
for n in $(seq 1 15); do
  kill -0 "$app"
  import -window "$wid" "$E/dashboard.png"
  convert "$E/dashboard.png" -resize 200% /tmp/simpleugs-dashboard-ocr.png
  tesseract /tmp/simpleugs-dashboard-ocr.png stdout --psm 11 2>/dev/null >"$E/dashboard-ocr.txt"
  if tr '\n' ' ' <"$E/dashboard-ocr.txt" | grep -Eiq 'No[[:space:]]+Workspaces[[:space:]]+Yet'; then rendered=1; break; fi
  sleep 1
done
test "$rendered" -eq 1
cat "$E/dashboard-ocr.txt"
# Locate the Settings control from the real screenshot, then click it
# using the native X11 input path. No frontend mock or dev server.
tesseract /tmp/simpleugs-dashboard-ocr.png stdout --psm 11 tsv 2>/dev/null > "$E/dashboard-ocr.tsv"
read -r x y < <(awk -F '\t' 'tolower($12)=="settings" && $11+0>20 {print int(($7+$9/2)/2), int(($8+$10/2)/2); exit}' "$E/dashboard-ocr.tsv")
xdotool mousemove --window "$wid" "$x" "$y" click 1
settings=0
for n in $(seq 1 15); do
  kill -0 "$app"
  import -window "$wid" "$E/settings.png"
  convert "$E/settings.png" -resize 200% /tmp/simpleugs-settings-ocr.png
  tesseract /tmp/simpleugs-settings-ocr.png stdout --psm 11 2>/dev/null >"$E/settings-ocr.txt"
  if grep -Eiq 'Language' "$E/settings-ocr.txt" && grep -Eiq 'Settings' "$E/settings-ocr.txt"; then settings=1; break; fi
  sleep 1
done
test "$settings" -eq 1
cat "$E/settings-ocr.txt"
# Native command trace output uses "[cmd] NAME ok elapsed=..."; the file
# sink may instead use "cmd=NAME ok elapsed=...". Both are actual
# backend trace bookends, so require the successful commands, not
# just the frontend text. Preserve the isolated native logs.
logdir="$HOME/.local/share/com.simpleugs.app/logs"
mkdir -p "$E/native-app-logs"
proven=0
for n in $(seq 1 15); do
  kill -0 "$app"
  if [ -d "$logdir" ]; then find "$logdir" -maxdepth 1 -type f -name '*.log' -exec cp -- {} "$E/native-app-logs/" \;; fi
  shopt -s nullglob
  logs=("$E/application.log" "$E/native-app-logs/"*.log)
  if grep -hE '(\[cmd\][[:space:]]+|cmd=)get_workspaces[[:space:]]+ok[[:space:]]+elapsed=' "${logs[@]}" > "$E/ipc-proof.txt" &&
     grep -hE '(\[cmd\][[:space:]]+|cmd=)get_log_path[[:space:]]+ok[[:space:]]+elapsed=' "${logs[@]}" >> "$E/ipc-proof.txt"; then proven=1; break; fi
  sleep 1
done
test "$proven" -eq 1
cat "$E/ipc-proof.txt"
printf 'PASS: installed native app displayed dashboard and Settings; backend get_workspaces succeeded.\n' | tee "$E/result.txt"
SMOKE
chmod 755 /tmp/simpleugs-run-desktop.sh
runuser -u desktoptest -- env -i PATH=/usr/local/bin:/usr/bin:/bin HOME=/home/desktoptest USER=desktoptest LOGNAME=desktoptest LANG=C.UTF-8 LC_ALL=C.UTF-8 XDG_RUNTIME_DIR=/tmp/simpleugs-desktop-runtime P4PORT=127.0.0.1:1 P4USER=demo P4CLIENT=demo GIT_CONFIG_NOSYSTEM=1 GIT_TERMINAL_PROMPT=0 timeout 180s dbus-run-session -- xvfb-run -a -s '-screen 0 1366x900x24 -nolisten tcp' bash /tmp/simpleugs-run-desktop.sh
dpkg -r simple-unreal-game-sync
if dpkg-query -W -f='${Status}\n' simple-unreal-game-sync 2>/dev/null | grep -Fxq 'install ok installed'; then exit 1; fi
test ! -e "$(cat /tmp/simpleugs-desktop-evidence/executable.txt)"
printf 'PASS: installed package removed.\n' >> /tmp/simpleugs-desktop-evidence/result.txt

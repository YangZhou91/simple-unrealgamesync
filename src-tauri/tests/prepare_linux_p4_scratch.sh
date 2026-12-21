#!/usr/bin/env bash
set -euo pipefail
p4_bin="$(realpath "${1:?trusted directory containing p4 and p4d}")"
test -x "$p4_bin/p4"; test -x "$p4_bin/p4d"
temp="$(mktemp -d /tmp/simpleugs-p4.XXXXXXXX)"
ln -s "$p4_bin/p4" "$temp/p4"; ln -s "$p4_bin/p4d" "$temp/p4d"
lab="$temp/lab"
mkdir -p "$lab"/{home,server,serverB,slow,"client A","client B","seed space"}
echo simpleugs-scratch-only > "$lab/SCRATCH-MARKER"
for server in server serverB; do
 env -i HOME="$lab/home" PATH=/usr/bin:/bin "$temp/p4d" -r "$lab/$server" -xi >&2
 env -i HOME="$lab/home" PATH=/usr/bin:/bin "$temp/p4d" -r "$lab/$server" -xu >&2
done
p4() { env -i HOME="$lab/home" PATH="$temp:/usr/bin:/bin" P4CONFIG=.p4config P4TICKETS="$lab/tickets" P4TRUST="$lab/trust" P4CHARSET=utf8 "$temp/p4" "$@"; }
fixture() (
 cd "$lab/$1"
 printf 'P4PORT=rsh:%s -r %s -i\nP4CLIENT=%s\nP4USER=%s_user\nP4CHARSET=utf8\n' "$temp/p4d" "$lab/$2" "$3" "$3" > .p4config
 p4 client -o | p4 client -i >&2
)
fixture 'seed space' server sugs_seed
fixture 'client A' server sugs_a
fixture 'client B' serverB sugs_b
(
 cd "$lab/seed space"
 mkdir -p Game/{Config,Source}
 printf 'UPPER\n' > Game/Config/Foo.ini
 printf 'lower\n' > Game/Config/foo.ini
 printf 'version1\n' > 'Game/Source/Hello World.cpp'
 printf '{}\n' > Game/Game.uproject
 p4 add Game/... >&2
 p4 submit -d 'Synthetic baseline' >&2
 p4 edit Game/Config/... 'Game/Source/Hello World.cpp' >&2
 printf 'UPPER2\n' > Game/Config/Foo.ini
 printf 'lower2\n' > Game/Config/foo.ini
 printf 'version2\n' > 'Game/Source/Hello World.cpp'
 p4 submit -d 'Synthetic changed files' >&2
)
(cd "$lab/client A"; p4 sync '@1' >&2)
cat > "$lab/delay-p4-server" <<SCRIPT
#!/bin/sh
echo \$\$ > "$lab/slow/wrapper.pid"
sleep 15
printf 'unexpected continuation\n' > "$lab/slow/continued"
exec "$temp/p4d" -r "$lab/server" -i
SCRIPT
chmod +x "$lab/delay-p4-server"
printf 'P4PORT=rsh:%s\nP4CLIENT=sugs_a\nP4USER=sugs_a_user\nP4CHARSET=utf8\n' "$lab/delay-p4-server" > "$lab/slow/.p4config"
printf '%s\n' "$lab"

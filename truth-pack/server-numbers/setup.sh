#!/usr/bin/env bash
# Java and the vanilla 1.21.1 server with its real names, for asking vanilla's own code (ask.sh). One command on a fresh Linux
# box; everything lands outside Git in ~/.mmt/game/1.21.1-server, and a second run only checks it is there.
set -euo pipefail
game=${MC_SERVER_GAME:-$HOME/.mmt/game/1.21.1-server}
mkdir -p "$game/libs"
get() { # url file sha1
  [ -f "$2" ] || { curl -fsSL --retry 6 --retry-all-errors "$1" -o "$2.part"; echo "$3  $2.part" | sha1sum -c --quiet; mv "$2.part" "$2"; }
}

if ! { command -v javac >/dev/null && [ "$(javac -version 2>&1 | grep -o '[0-9]*' | head -1)" -ge 21 ]; } && [ ! -x "$game/jdk/bin/javac" ]; then
  mkdir -p "$game/jdk"
  arch=$(uname -m | sed 's/x86_64/x64/')
  curl -fsSL --retry 6 --retry-all-errors "https://api.adoptium.net/v3/binary/latest/21/ga/linux/$arch/jdk/hotspot/normal/eclipse" | tar xz -C "$game/jdk" --strip-components=1
fi
[ -x "$game/jdk/bin/javac" ] && PATH="$game/jdk/bin:$PATH"

get https://piston-data.mojang.com/v1/objects/59353fb40c36d304f2035d51e7d6e6baa98dc05c/server.jar "$game/server.jar" 59353fb40c36d304f2035d51e7d6e6baa98dc05c
get https://piston-data.mojang.com/v1/objects/03f8985492bda0afc0898465341eb0acef35f570/server.txt "$game/server.txt" 03f8985492bda0afc0898465341eb0acef35f570
if [ ! -f "$game/server-named.jar" ]; then
  get https://maven.neoforged.net/releases/net/neoforged/AutoRenamingTool/2.0.4/AutoRenamingTool-2.0.4-all.jar "$game/rename.jar" "$(curl -fsSL https://maven.neoforged.net/releases/net/neoforged/AutoRenamingTool/2.0.4/AutoRenamingTool-2.0.4-all.jar.sha1)"
  # The jar Mojang ships is a wrapper: the server and its libraries are jars inside it.
  python3 -I - "$game" <<'P'
import os, sys, zipfile
game = sys.argv[1]
with zipfile.ZipFile(game + "/server.jar") as jar:
    for name in jar.namelist():
        if name.startswith("META-INF/versions/") and name.endswith(".jar"): open(game + "/inner.jar", "wb").write(jar.read(name))
        if name.startswith("META-INF/libraries/") and name.endswith(".jar"): open(game + "/libs/" + os.path.basename(name), "wb").write(jar.read(name))
P
  java -jar "$game/rename.jar" --input "$game/inner.jar" --output "$game/named.part.jar" --map "$game/server.txt" --reverse > "$game/rename.log" 2>&1 || { tail -20 "$game/rename.log"; exit 1; }
  python3 -I - "$game/named.part.jar" "$game/named.part2.jar" <<'P' # renamed classes no longer match the jar's signature
import sys, zipfile
with zipfile.ZipFile(sys.argv[1]) as old, zipfile.ZipFile(sys.argv[2], "w", zipfile.ZIP_DEFLATED, compresslevel=1) as new:
    for item in old.infolist():
        if not item.filename.startswith("META-INF/"): new.writestr(item, old.read(item))
P
  rm "$game/named.part.jar"
  mv "$game/named.part2.jar" "$game/server-named.jar"
fi
echo "the vanilla 1.21.1 server is ready in $game"

# times.sh <repo> <Class> <only> <secs>: runs and samples the stack every 2 s
G=~/.mmt/game/1.21.1-server; D=/var/tmp/rec/times; rm -rf $D; mkdir -p $D/cls $D/out
javac -nowarn -Xlint:none -proc:none -d $D/cls -cp "$G/server-named.jar:$G/libs/*" $1/truth-pack/server-numbers/ask/*.java 2>&1 | grep -A2 error
cd $D/cls; timeout -k 5 $4 java -Xmx3g -Donly="$3" -Djava.io.tmpdir=$D/cls --add-opens java.base/java.lang=ALL-UNNAMED -cp "$D/cls:$G/server-named.jar:$G/libs/*" $2 $D/out > $D/log 2>&1 &
W=$!; sleep 12; P=$(pgrep -P $W java | head -1); [ -z "$P" ] && P=$(pgrep -f "$D/cls.*$2" | tail -1)
while kill -0 $W 2>/dev/null; do jstack $P 2>/dev/null | sed -n '/^"main"/,/^$/p' | grep '^\s*at' | head -30 > $D/s; { date +%T; grep -vE "java\.|jdk\." $D/s | head -14; grep -m2 'at Ask' $D/s; echo; } >> $D/stacks; sleep 2; done
grep STDOUT $D/log | sed 's/.*STDOUT\]: //' | tail -12 | cut -c1-1500

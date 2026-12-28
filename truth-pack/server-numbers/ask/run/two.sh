#!/bin/bash
# two.sh <repo> <Class> <family>: records a family, says how it went; the run before is kept beside it to compare with
G=~/.mmt/game/1.21.1-server; D=/var/tmp/rec/run-$3; mkdir -p $D/out $D/before; rm -rf $D/cls; mkdir $D/cls
javac -nowarn -Xlint:none -proc:none -d $D/cls -cp "$G/server-named.jar:$G/libs/*" $1/truth-pack/server-numbers/ask/*.java 2>&1 | grep -A2 error
[ -f $D/out/$3.said.gz ] && cp $D/out/* $D/before/
cd $D/cls && (time java -Xmx3g -Djava.io.tmpdir=$D/cls --add-opens java.base/java.lang=ALL-UNNAMED -cp "$D/cls:$G/server-named.jar:$G/libs/*" $2 $D/out > $D/log 2>&1) 2>&1 | grep real
grep STDOUT $D/log | sed 's/.*STDOUT\]: //' | grep -vE 'never woke' | tail -${4:-3} | cut -c1-6000
[ -f $D/before/$3.said.gz ] && python3 -I /var/tmp/rec/cmp.py $3 $D/before/ $D/out/

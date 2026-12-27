#!/bin/sh
# Run Files.java, Conf.java, Dispatch.java, Lambdas.java, Threads.java, Annotations.java, Net.java, Stacks.java, Services.java, Arrays.java, Leaves.java, Ciphers.java, Curves.java, Handles.java, Generics.java, Shortcuts.java, Modules.java, Patterns.java, Locks.java, Natives.java and Gc.java on a real JDK and on blood-jvm (real JDK bytecode from its .jmods); the lines must
# match. Gc.java also runs with the collector forced every 500 safepoints. Every method is compiled on its first call
# (`BLOOD_JVM_JIT_AFTER=1`), so compiled code runs every case.
# The cases run side by side, so the suite costs about as long as its slowest one.
# usage: conformance/run.sh <blood-jvm binary> <JDK 21 home>
set -eu
bin=$(realpath "$1") jdk=$2 here=$(dirname "$(realpath "$0")") work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
typed() { sleep 4; echo typed; } # the line Threads.java's console thread waits for
check() { # <class> <label> [run-pack flags]
    class=$1 label=$2 work=$work/$3; shift 3
    mkdir -p "$work/classes" "$work/pack"
    "$jdk/bin/javac" -encoding utf8 -d "$work/classes" "$here/$class.java" || { echo "conformance $label: MISMATCH (javac failed)"; exit 1; }
    # The library a case brings, as a plugin's jar does.
    [ ! -f "$here/$class.c" ] || cc -shared -fPIC -O1 -I "$jdk/include" -I "$jdk/include/linux" -o "$work/classes/lib$(echo "$class" | tr A-Z a-z).so" "$here/$class.c" -lpthread || { echo "conformance $label: MISMATCH (cc failed)"; exit 1; }
    rm -f "$work/classes/$class"'$Gone.class' # a class named `Gone` is one the program probes for and lacks
    [ ! -d "$here/$class.resources" ] || cp -r "$here/$class.resources/." "$work/classes/"
    "$jdk/bin/jar" cf "$work/pack/server.jar" -C "$work/classes" .
    (cd "$work" && typed | "$jdk/bin/java" -Dstdout.encoding=UTF-8 -cp "$work/pack/server.jar" "$class" 2>/dev/null) | head -n 1 > "$work/expected" || true
    # Each program ends by throwing its result line, which HotSpot prints and run-pack reports as the blocker.
    if [ ! -s "$work/expected" ]; then
        typed | "$jdk/bin/java" -Dstderr.encoding=UTF-8 -cp "$work/pack/server.jar" "$class" 2>&1 >/dev/null \
            | sed -n 's/^Exception in thread "main" java.lang.RuntimeException: \(R:.*\)$/\1/p' > "$work/expected" || true
    fi
    # A case that runs past 60 s is a mismatch (a hang), so the suite always ends.
    typed | BLOOD_JVM_JIT_AFTER=1 timeout 60 "$bin" run-pack --pack "$work/pack" --entry "$class" --jmods "$jdk/jmods" --aot-cache "$work/aot" --no-weave "$@" > "$work/out" || true
    sed -n 's/^PACK_BLOCKER .*RuntimeException: \(R:.*\) at pc=[0-9]*)$/\1/p' "$work/out" > "$work/got"
    if [ -s "$work/expected" ] && cmp -s "$work/expected" "$work/got"; then
        echo "conformance $label: match"
        grep '^PACK_GC' "$work/out" || true
    else
        echo "conformance $label: MISMATCH"; cat "$work/expected"; cat "$work/out"; exit 1
    fi
}
n=0 jobs=
run() { # <class> <label> [run-pack flags]: one case in the background, reported in order below
    n=$((n + 1)) class=$1 label=$2; shift 2
    check "$class" "$label" "$n" "$@" > "$work/$n.report" 2>&1 & jobs="$jobs $n:$!"
}
run Conf Conf
run Dispatch Dispatch
run Natives Natives
run Natives "Natives (collected every 500)" --gc-stress 500
run Lambdas Lambdas
run Threads Threads
run Annotations Annotations
run Net Net
run Stacks Stacks
run Services Services
run Arrays Arrays
run Leaves Leaves
run Ciphers Ciphers
run Curves Curves
run Handles Handles
run Generics Generics
run Shortcuts Shortcuts
run Modules Modules
run Patterns Patterns
run Locks Locks
run Gc Gc
run Files Files
run Gc "Gc --gc-stress" --gc-stress 500
failed=0
for job in $jobs; do
    wait "${job#*:}" || failed=1
    cat "$work/${job%:*}.report"
done
exit $failed

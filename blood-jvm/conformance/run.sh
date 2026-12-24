#!/bin/sh
# Run Conf.java, Dispatch.java, Lambdas.java, Threads.java, Annotations.java, Net.java, Stacks.java, Services.java, Arrays.java, Handles.java and Gc.java on a real JDK and on blood-jvm (real JDK bytecode from its .jmods); the lines must
# match. Gc.java also runs with the collector forced every 500 safepoints, as do the other --gc-stress runs.
# usage: conformance/run.sh <blood-jvm binary> <JDK 21 home>
set -eu
bin=$(realpath "$1") jdk=$2 here=$(dirname "$(realpath "$0")") work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
check() { # <class> <label> [run-pack flags]
    class=$1 label=$2; shift 2
    rm -rf "$work/classes" "$work/pack"
    mkdir "$work/classes" "$work/pack"
    "$jdk/bin/javac" -encoding utf8 -d "$work/classes" "$here/$class.java"
    [ ! -d "$here/$class.resources" ] || cp -r "$here/$class.resources/." "$work/classes/"
    "$jdk/bin/jar" cf "$work/pack/server.jar" -C "$work/classes" .
    "$jdk/bin/java" -Dstdout.encoding=UTF-8 -cp "$work/pack/server.jar" "$class" 2>/dev/null | head -n 1 > "$work/expected" || true
    # Each program ends by throwing its result line, which HotSpot prints and run-pack reports as the blocker.
    if [ ! -s "$work/expected" ]; then
        "$jdk/bin/java" -Dstderr.encoding=UTF-8 -cp "$work/pack/server.jar" "$class" 2>&1 >/dev/null \
            | sed -n 's/^Exception in thread "main" java.lang.RuntimeException: \(R:.*\)$/\1/p' > "$work/expected" || true
    fi
    "$bin" run-pack --pack "$work/pack" --entry "$class" --jmods "$jdk/jmods" --aot-cache "$work/aot" --no-weave "$@" > "$work/out" || true
    sed -n 's/^PACK_BLOCKER .*RuntimeException: \(R:.*\) at pc=[0-9]*)$/\1/p' "$work/out" > "$work/got"
    if [ -s "$work/expected" ] && cmp -s "$work/expected" "$work/got"; then
        echo "conformance $label: match"
        grep '^PACK_GC' "$work/out" || true
    else
        echo "conformance $label: MISMATCH"; cat "$work/expected"; cat "$work/out"; exit 1
    fi
}
check Conf Conf
check Dispatch Dispatch
check Lambdas Lambdas
check Lambdas "Lambdas --gc-stress" --gc-stress 500
check Threads Threads
check Threads "Threads --gc-stress" --gc-stress 500
check Annotations Annotations
check Annotations "Annotations --gc-stress" --gc-stress 500
check Net Net
check Net "Net --gc-stress" --gc-stress 500
check Stacks Stacks
check Stacks "Stacks --gc-stress" --gc-stress 500
check Services Services
check Services "Services --gc-stress" --gc-stress 500
check Arrays Arrays
check Arrays "Arrays --gc-stress" --gc-stress 500
check Handles Handles
check Handles "Handles --gc-stress" --gc-stress 500
check Gc Gc
check Gc "Gc --gc-stress" --gc-stress 500

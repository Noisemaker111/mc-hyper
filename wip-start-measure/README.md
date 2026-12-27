Scripts of the box this was measured on, to delete before a pull request. Paths under /srv/t3/.cache/pp-kit, /srv/t3/.cache/pp-x and /dev/shm/pp-* are that box's; `setup.ts` makes the server folder.

# Measuring the 15-plugin Paper start on this box
The box has 4 cores and 8 GB, and one server takes 3.6 GB. So every build and run goes through these scripts, which take turns on one lock. Never start a server or build around them.
Run them from your own mc-hyper checkout. Use your own names under /tmp for what you build.
- `sh /srv/t3/.cache/pp-kit/b.sh /tmp/<you>-server [--symbols]` builds the server.
- Run "before" and "after" in one command, several runs each: only the newest three kept starts stay on disk, and the others' runs push yours out.
- `BIN=/tmp/<you>-server python3 /srv/t3/.cache/pp-kit/r.py <label> <runs>` starts it on a used folder (first waits until 22 s after the last run, or CoreProtect waits for its own lock). `FRESH=1` gives an untouched folder, `COLD=1` that and no kept start. "start" is seconds to the first tick; compare that and cpu. The first run of a new binary makes its kept start, so it does not count as a warm one.
- CPU by root cause: build with `--symbols`, add `BLOOD_JVM_PROFILE=/dev/shm/<you>-prof` at the end of the r.py line, then `PROF=/dev/shm/<you>-prof python3 /srv/t3/.cache/pp-kit/cause.py <cpu seconds before the first tick: about 13 used, 24 cold>`. A sample is 4 ms. Delete the profile after (150 MB).
- `sh /srv/t3/.cache/pp-kit/cli.sh /tmp/<you>-jvm`, then from blood-jvm/ `flock /srv/t3/.cache/pp-kit/lock sh conformance/run.sh /tmp/<you>-jvm /usr/lib/jvm/java-21-openjdk-amd64` compares with real Java; every case must match.
- `JAVA_HOME=/usr/lib/jvm/java-21-openjdk-amd64 flock /srv/t3/.cache/pp-kit/lock bun truth-pack/server/score.ts --family paper` must say 58 of 58 (56 with only CoreProtect's "Time taken" line is a known flake; run again).

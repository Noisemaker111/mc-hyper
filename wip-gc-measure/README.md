Drop this folder before the pull request. Scripts used to measure the collector on a 15-plugin Paper start.

They expect to live in `~/.cache/gcwork`, with two detached worktrees of trunk beside them, `base` and `new`, and the
checkout's path in `sync.sh` and `folder.ts` changed to yours. Run `score.ts --family paper` once first: it fetches the
server and plugins.

- `sync.sh base|new [hist]`: puts a temporary timing line in a copy of the collector and builds the server.
- `r.py used|cold <runs> base new`: starts each in turn; prints wall, CPU, rss, and mark and sweep ms per collection.
  `used` starts each once first, to keep the start and use the folder. `cold` has not been run yet.
- `prof.py new`: samples a start and prints the marking and sweeping loops by instruction.

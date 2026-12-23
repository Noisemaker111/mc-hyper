# Launch the native Blood edit-watch monitor directly (~5 MB RAM), falling back
# to `bun tools/edit-check.ts` when `edit-watch` is absent or EDIT_WATCH_RUNTIME=node|bun.
$runtime = if ($env:EDIT_WATCH_RUNTIME) { $env:EDIT_WATCH_RUNTIME.ToLowerInvariant() } else { "" }
if ($runtime -notin @("node", "bun") -and (Get-Command edit-watch -ErrorAction SilentlyContinue)) {
  & edit-watch @args
  exit $LASTEXITCODE
}
& bun (Join-Path $PSScriptRoot "edit-check.ts") @args
exit $LASTEXITCODE

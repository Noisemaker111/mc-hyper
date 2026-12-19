param([Parameter(Mandatory)][string]$Evidence, [switch]$Craft, [switch]$Grid, [switch]$Reference, [string]$RejoinFrom)
$ErrorActionPreference = 'Stop'
if ($Reference) { $Grid = $true }
if ($Grid) { $Craft = $true }
$base = (Resolve-Path $Evidence).Path
$runs = (Resolve-Path "$PSScriptRoot/../.runs").Path
if ((Split-Path $base) -ne $runs -or (Split-Path $base -Leaf) -notmatch '^registry-[\w-]+$') {
    throw "Expected a disposable registry-proof run"
}
$mmt = if ($env:MMT_ROOT) { $env:MMT_ROOT } else { "$PSScriptRoot/../../modding-accelerator" }
$receipt = Get-Content -LiteralPath "$base/receipt.json" -Raw | ConvertFrom-Json
if ($receipt.PSObject.Properties.Name -contains "inputs") {
    & bun "$mmt/bench/oracle/run.ts" verify-inputs "$base/receipt.json"
    if ($LASTEXITCODE -ne 0) { throw "The registry baseline uses different MMT contracts" }
} else {
    Write-Warning "Legacy registry baseline without version contract hashes"
}
$dir = Join-Path $base ("desktop-" + [guid]::NewGuid().ToString("N"))
$game = "$HOME/.mmt/game/1.21.1"
$stock = Join-Path $base "stock"
if ($RejoinFrom) {
    if ($Craft -or $RejoinFrom -notmatch '^desktop-[a-f0-9]{32}$') { throw 'Expected a previous desktop run name only' }
    $stock = Join-Path $base "$RejoinFrom/server"
    if (!(Select-String -Quiet -SimpleMatch 'saved chunks=1 blocks=1' "$base/$RejoinFrom/client.out")) {
        throw 'Expected a completed craft and save'
    }
}
if ($Craft -and !(Test-Path "$base/craft-setup.json")) { throw "Use registry-proof --join --craft first" }
if ((Get-FileHash "$game/client.jar" -Algorithm SHA1).Hash -ne '30c73b1c5da787909b2f73340419fdf13b9def88') {
    throw "Expected stock Minecraft 1.21.1"
}
$binary = (Resolve-Path "$PSScriptRoot/../target/debug/mchyper-server.exe").Path
New-Item -ItemType Directory "$dir/client/assets/indexes" | Out-Null
$server = "$dir/mchyper-server.exe"
Copy-Item -LiteralPath $binary -Destination $server
Copy-Item -LiteralPath "$base/inline.bin" -Destination "$dir/1.21.1.registries"
Copy-Item -LiteralPath "$base/generated/reports/items.json" -Destination "$dir/1.21.1.items.json"
Copy-Item -LiteralPath "$mmt/knowledge/crafting-remainders-1.21.1.json" -Destination $dir
Write-Output $dir
function Get-ServerManifest($root) {
    Get-ChildItem -LiteralPath $root -File -Recurse | ForEach-Object {
        $_.FullName.Substring($root.Length) + " " + (Get-FileHash -LiteralPath $_.FullName).Hash
    }
}
$before = Get-ServerManifest $stock
Copy-Item -LiteralPath $stock -Destination "$dir/server" -Recurse
$metadata = Get-Content "$game/1.21.1.json" -Raw | ConvertFrom-Json
$index = "$dir/client/assets/indexes/17.json"
Invoke-WebRequest $metadata.assetIndex.url -OutFile $index
if ((Get-FileHash $index -Algorithm SHA1).Hash -ne $metadata.assetIndex.sha1) { throw "Bad index" }
# Muted offline smoke profile. Fetch only UI resources needed for the join.
$objects = (Get-Content $index -Raw | ConvertFrom-Json -AsHashtable).objects
foreach ($entry in $objects.GetEnumerator()) {
    if ($entry.Key -notmatch '^(icons/|minecraft/(font/|resourcepacks/|textures/gui/title/)|realms/lang/en_us.json)') { continue }
    $hash = $entry.Value.hash
    $relative = $hash.Substring(0,2) + "/" + $hash
    $target = "$dir/client/assets/objects/$relative"
    $cached = "$HOME/.mmt/client/assets/objects/$relative"
    New-Item -ItemType Directory (Split-Path $target) -Force | Out-Null
    if (Test-Path $cached) { Copy-Item $cached $target }
    else { Invoke-WebRequest "https://resources.download.minecraft.net/$relative" -OutFile $target }
    if ((Get-FileHash $target -Algorithm SHA1).Hash -ne $hash) { throw "Bad asset $hash" }
}
function Save-GameFrame($client,$path) {
    Add-Type -AssemblyName System.Drawing
    Add-Type 'using System; using System.Runtime.InteropServices; public class WindowProof { [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint flags); [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out System.Drawing.Rectangle rect); }' -ReferencedAssemblies System.Drawing.Primitives
    $rect=[Drawing.Rectangle]::Empty
    $h=$client.MainWindowHandle
    if (![WindowProof]::GetWindowRect($h,[ref]$rect)) { throw "No window" }
    $b=[Drawing.Bitmap]::new($rect.Width-$rect.X,$rect.Height-$rect.Y)
    $g=[Drawing.Graphics]::FromImage($b)
    $dc=$g.GetHdc()
    $ok=[WindowProof]::PrintWindow($h,$dc,2)
    $g.ReleaseHdc($dc)
    $g.Dispose()
    $b.Save($path)
    $b.Dispose()
    if (!$ok) { throw 'Capture failed' }
}
$libs = Get-ChildItem "$game/libraries" -Recurse -Filter *.jar | Where-Object Name -NotMatch 'natives-windows-(arm64|x86)'
$cp = (@("$game/client.jar") + $libs.FullName) -join ';'
$endpoint = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback,0)
$endpoint.Start()
$endpointPort = $endpoint.LocalEndpoint.Port
$address = "127.0.0.1:" + $endpointPort
$endpoint.Stop()
$saveFlag = if ($Craft) { "--save-world" } else { "" }
if ($Reference) {
    $jar = "$game/server.jar"
    if ((Get-FileHash $jar -Algorithm SHA1).Hash -ne '59353fb40c36d304f2035d51e7d6e6baa98dc05c') { throw "Wrong server jar" }
    $info = [Diagnostics.ProcessStartInfo]::new("java")
    $info.WorkingDirectory = "$dir/server"
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.RedirectStandardInput = $true
    $info.Arguments = "-Xmx2G -jar `"$jar`" nogui --port $endpointPort"
    $hostProcess = [Diagnostics.Process]::Start($info)
} else {
    $hostProcess = Start-Process $server -WorkingDirectory "$dir/server" -ArgumentList "--serve --pack . --vanilla --multiplayer --bind $address $saveFlag" -WindowStyle Hidden -PassThru -RedirectStandardOutput "$dir/server.out" -RedirectStandardError "$dir/server.err"
}
try {
    $deadline = [DateTime]::UtcNow.AddSeconds(60)
    if ($Reference) {
        while (!(Select-String -Quiet "Done \(" "$dir/server/logs/latest.log" -ErrorAction SilentlyContinue) -or (Get-Item "$dir/server/logs/latest.log").LastWriteTime -lt $hostProcess.StartTime) {
            if ($hostProcess.WaitForExit(200) -or [DateTime]::UtcNow -gt $deadline) { throw "Stock server startup failed" }
        }
    } else {
        while (!(Select-String -Quiet "listening on" "$dir/server.out")) {
            if ($hostProcess.WaitForExit(200) -or [DateTime]::UtcNow -gt $deadline) {
                throw "Server did not start. $(Get-Content "$dir/server.err" -Raw)"
            }
        }
        & bun "$PSScriptRoot/configuration-proof.ts" $base $endpointPort
        if ($LASTEXITCODE -ne 0) { throw "Registry negotiation diverged from stock" }
    }
    Set-Content "$dir/client/options.txt" "pauseOnLostFocus:false`nonboardAccessibility:false`nrenderDistance:4`nrealmsNotifications:false`nsoundCategory_master:0.0"
    $javaArgs = @('-Xmx2G','--enable-native-access=ALL-UNNAMED','-cp',"`"$cp`"",$metadata.mainClass,'--username','HorizonProbe','--uuid','c63dc98f330133bd8ec0c1a8d3c6f512','--accessToken','0','--version','1.21.1','--gameDir','.','--assetsDir','assets','--assetIndex','17','--quickPlayMultiplayer',$address)
    $client = Start-Process java -WorkingDirectory "$dir/client" -ArgumentList $javaArgs -PassThru -WindowStyle Hidden -RedirectStandardOutput "$dir/client.out" -RedirectStandardError "$dir/client.err"
    $deadline = [DateTime]::UtcNow.AddSeconds(90)
    $joinLog = if ($Reference) { "$dir/server/logs/latest.log" } else { "$dir/client.out" }
    while (!(Select-String -Quiet -SimpleMatch 'HorizonProbe joined the game' $joinLog)) {
        if ($client.WaitForExit(500) -or [DateTime]::UtcNow -gt $deadline) { throw "Stock client failed to join" }
    }
    if ($Craft -or $RejoinFrom) {
        & "$PSScriptRoot/stock-craft.ps1" $client $dir -Grid:$Grid -Reference:$Reference -Rejoin:([bool]$RejoinFrom)
    } elseif ($client.WaitForExit(42000)) { throw "Stock client exited $($client.ExitCode)" }
    if ((Select-String -Quiet -Pattern 'disconnected|Timed out|Connection lost' "$dir/client.out")) { throw "Stock client disconnected after joining" }
    Save-GameFrame $client "$dir/frame.png"
    Write-Output "Join confirmed. Inspect frame.png for world rendering."
} finally {
    if ($client -and !$client.HasExited) {
        $null = $client.CloseMainWindow()
        if (!$client.WaitForExit(10000)) { $client.Kill() }
    }
    if ($Reference -and !$hostProcess.HasExited) {
        $hostProcess.StandardInput.WriteLine("stop")
        $null = $hostProcess.WaitForExit(30000)
    }
    if (!$hostProcess.HasExited) { $hostProcess.Kill(); $hostProcess.WaitForExit() }
    $unchanged = if ($Craft) { @($stock) } else { @($stock, "$dir/server") }
    foreach ($root in $unchanged) {
        if (Compare-Object $before (Get-ServerManifest $root)) { throw "Unexpected server write in $root" }
    }
}

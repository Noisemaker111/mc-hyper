# Address only the isolated client's GLFW window. Never send global input.
param([Diagnostics.Process]$Client, [string]$Directory, [switch]$Grid, [switch]$Reference, [switch]$Rejoin)
$ErrorActionPreference = 'Stop'
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class MinecraftInput {
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint msg, int key, int bits);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out int id);
}
"@
function Send-GameMessage([int]$Message, [int]$Key, [int]$Bits) {
    $Client.Refresh()
    $handle = $Client.MainWindowHandle
    $ownerId = 0
    $null = [MinecraftInput]::GetWindowThreadProcessId($handle, [ref]$ownerId)
    if ($Client.HasExited -or $ownerId -ne $Client.Id -or $Client.MainWindowTitle -notlike 'Minecraft 1.21.1*') { throw "Lost isolated client" }
    if (![MinecraftInput]::PostMessage($handle,$Message,$Key,$Bits)) { throw "Cannot send game input" }
}
function Wait-GameFrame([string]$Name,[scriptblock]$Ready) {
    $deadline = [DateTime]::UtcNow.AddSeconds(15)
    do {
        Save-GameFrame $Client "$Directory/$Name.png"
        $frame = [Drawing.Bitmap]::FromFile("$Directory/$Name.png")
        try {
            if (& $Ready $frame) { return }
        } finally { $frame.Dispose() }
    } until ($Client.WaitForExit(100) -or [DateTime]::UtcNow -gt $deadline)
    throw "Client did not render $Name"
}
function Send-GameCommand([string]$Command, [string]$Expected) {
    Send-GameMessage 0x100 84 0x140001
    Send-GameMessage 0x101 84 0xC0140001
    # The chat overlay dims the fixed hotbar rim. Terrain brightness varies with daylight.
    Wait-GameFrame chat { param($image) $image.GetPixel(430,505).GetBrightness() -lt 0.34 }
    foreach ($ch in "/$Command".ToCharArray()) { Send-GameMessage 0x102 ([int]$ch) 1 }
    # Text and Enter are delivered in order by the same window queue.
    Send-GameMessage 0x100 13 0x1c0001
    Send-GameMessage 0x101 13 0xC01C0001
    $deadline = [DateTime]::UtcNow.AddSeconds(8)
    while (!(Select-String -Quiet -Pattern $Expected "$Directory/client.out")) {
        if ($Client.WaitForExit(200) -or [DateTime]::UtcNow -gt $deadline) {
            Save-GameFrame $Client "$Directory/failure.png"
            throw "No response matching $Expected"
        }
    }
}
Wait-GameFrame world { param($image) $image.GetPixel(281,506).GetBrightness() -gt 0.7 }
Save-GameFrame $Client "$Directory/before.png"
if ($Rejoin) {
    Wait-GameFrame restored { param($image)
        foreach ($x in 350,430,510) {
            $color = $image.GetPixel($x,255)
            if ($color.R -le $color.B + 25) { return $false }
        }
        return $true
    }
    Send-GameCommand "inv" "items=3 slots=1 \[minecraft:oak_planksx3\]"
    return
}
if (!$Reference) { Send-GameCommand "inv" "minecraft:oak_logx1" }
if ($Grid) {
    function Select-InventorySlot([int]$X,[int]$Y) {
        $point = ($Y -shl 16) -bor $X
        Send-GameMessage 0x200 0 $point
        Start-Sleep -Milliseconds 100 # watch-run: ok (mouse hover across a game tick before clicking)
        Send-GameMessage 0x201 1 $point
        Send-GameMessage 0x202 0 $point
        Start-Sleep -Milliseconds 100 # watch-run: ok (separate physical clicks by two game ticks)
    }
    Send-GameMessage 0x100 69 0x120001
    Send-GameMessage 0x101 69 0xC0120001
    Wait-GameFrame inventory { param($image) $image.GetPixel(255,120).GetBrightness() -gt 0.65 }
    Select-InventorySlot 283 374
    Select-InventorySlot 463 126
    Save-GameFrame $Client "$Directory/recipe.png"
    Select-InventorySlot 575 146
    Select-InventorySlot 283 374
    Save-GameFrame $Client "$Directory/result.png"
    Send-GameMessage 0x100 27 0x010001
    Send-GameMessage 0x101 27 0xC0010001
    Wait-GameFrame closed { param($image) $image.GetPixel(281,506).GetBrightness() -gt 0.7 }
    if (!$Reference) { Send-GameCommand "inv" "minecraft:oak_planksx4" }
} else {
    Send-GameCommand "craft planks" "crafted minecraft:oak_planksx4"
}
Wait-GameFrame hotbar { param($image) $image.GetPixel(285,496).R -gt 55 }
Save-GameFrame $Client "$Directory/crafted.png"
Send-GameMessage 0x204 2 0
Start-Sleep -Milliseconds 80 # watch-run: ok (physical right-button hold across a 50 ms game tick)
Send-GameMessage 0x205 0 0
Wait-GameFrame placed { param($image) $color = $image.GetPixel(430,255); $color.R -gt $color.B + 25 }
if (!$Reference) { Send-GameCommand "inv" "minecraft:oak_planksx3" }
if (!$Reference) { Send-GameCommand "save-all" "saved chunks=1 blocks=1" }

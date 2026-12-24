# Runs MacWin on a real Windows desktop with two Chrome profiles and a toast, drives it with
# the mouse and keyboard, and saves screenshots. Usage: live.ps1 <macwin.exe> <output folder>
param([string]$Exe, [string]$Out)
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class U {
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, int d, IntPtr e);
  [DllImport("user32.dll")] public static extern void keybd_event(byte k, byte s, uint f, IntPtr e);
}
"@
[U]::SetProcessDPIAware() | Out-Null
$b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
"Screen $($b.Width)x$($b.Height)"
function Shot($n) {
  $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.CopyFromScreen(0, 0, 0, 0, $bmp.Size)
  $bmp.Save("$Out\$n.png"); $g.Dispose(); $bmp.Dispose()
  "=== $n"
  Get-Content $env:MACWIN_STATE -ErrorAction SilentlyContinue | Where-Object { $n -match "02|04|08" -or $_ -match "^(preview|not|pace)" }
}
# This throwaway machine has nobody to answer the notification permission.
$store = "Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\userNotificationListener"
foreach ($k in "HKLM:\$store", "HKCU:\$store", "HKCU:\$store\NonPackaged") {
  New-Item -Force $k | Out-Null
  Set-ItemProperty $k Value Allow
}
$env:MACWIN_STATE = "$env:TEMP\macwin-state.txt"
function MoveTo($x, $y) { [U]::SetCursorPos($x, $y) | Out-Null; [U]::mouse_event(1, 1, 0, 0, 0) }
function Click { [U]::mouse_event(2, 0, 0, 0, 0); Start-Sleep -m 90; [U]::mouse_event(4, 0, 0, 0, 0) }
function Key($k, $mod = 0) {
  if ($mod) { [U]::keybd_event($mod, 0, 0, 0) }
  [U]::keybd_event($k, 0, 0, 0); Start-Sleep -m 60; [U]::keybd_event($k, 0, 2, 0)
  if ($mod) { [U]::keybd_event($mod, 0, 2, 0) }
}
function Toast($title, $body) {
  # Windows PowerShell can use WinRT types directly.
  powershell -NoProfile -Command @"
[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType=WindowsRuntime] > `$null
[Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom, ContentType=WindowsRuntime] > `$null
`$x = New-Object Windows.Data.Xml.Dom.XmlDocument
`$x.LoadXml('<toast><visual><binding template="ToastGeneric"><text>$title</text><text>$body</text></binding></visual></toast>')
[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe').Show((New-Object Windows.UI.Notifications.ToastNotification `$x))
"@
}

$chrome = "$env:ProgramFiles\Google\Chrome\Application\chrome.exe"
foreach ($p in "Default", "Profile 1") {
  Start-Process $chrome "--profile-directory=`"$p`"", "--no-first-run", "--no-default-browser-check", "--window-size=700,450", "about:blank"
  Start-Sleep 5
}
Start-Process notepad; Start-Sleep 2
$mac = Start-Process $Exe -PassThru -RedirectStandardError "$Out\stderr.txt"
$cx = [int]($b.Width / 2)
MoveTo $cx 400
Start-Sleep -m 2600; Shot "01_hello"
Start-Sleep 6; Shot "02_desktop"
MoveTo $cx 8; Start-Sleep -m 1500; Shot "03_notch"
# Turn pages for a while and see how evenly the frames come.
function Pace($what, $turn) {
  foreach ($i in 1..12) { & $turn $i; Start-Sleep -m 350; if ($i % 3 -eq 0) { "$what $(Select-String '^pace' $env:MACWIN_STATE | ForEach-Object Line)" } }
}
Pace "notch" { param($i) [U]::mouse_event(0x800, 0, 0, $(if ($i % 6 -lt 3) { -120 } else { 120 }), 0) }
MoveTo $cx 400; Start-Sleep 1
Key 0x20 0x11; Start-Sleep 1
foreach ($c in "CHR".ToCharArray()) { Key ([byte]$c); Start-Sleep -m 120 }
Start-Sleep 2; Shot "04_search"
Key 0x1B; Start-Sleep -m 400; Key 0x1B; Start-Sleep 1
Toast "Hello from Windows" "A real toast, shown by MacWin"
foreach ($i in 1..4) { Start-Sleep -m 700; Shot "05_toast_$i" }
# Rest on every Dock icon.
$y = $b.Height - 30
for ($x = $cx - 300; $x -le $cx + 300; $x += 48) { MoveTo $x $y; Start-Sleep -m 1700; Shot "06_dock_$x" }
MoveTo $cx 400; Start-Sleep 1
MoveTo ($b.Width - 40) 10; Click; Start-Sleep 1; Shot "07_notification_center"
MoveTo 60 500; Click; Start-Sleep 1
& $Exe --launchpad; Start-Sleep 3; Shot "08_launchpad"
Pace "launchpad" { param($i) Key $(if ($i % 2) { 0x22 } else { 0x21 }) }
Key 0x22; Start-Sleep -m 90; Shot "08_launchpad_sliding"
Key 0x1B; Start-Sleep 1; Shot "09_after"
Copy-Item "$env:APPDATA\MacWin\config.toml" $Out -ErrorAction SilentlyContinue
"Alive: $(-not $mac.HasExited)"
& $Exe --quit; Start-Sleep 2
"Quit cleanly: $($mac.HasExited) (exit code $($mac.ExitCode))"
Get-Content "$Out\stderr.txt"
if (-not $mac.HasExited) { Stop-Process $mac }

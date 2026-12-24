param([string]$Exe)
$T = "$env:TEMP\live"; New-Item -ItemType Directory -Force $T | Out-Null
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices; using System.Text;
public static class U {
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, int d, IntPtr e);
  [DllImport("user32.dll")] public static extern void keybd_event(byte k, byte s, uint f, IntPtr e);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowEx(IntPtr p, IntPtr a, string c, string t);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
}
"@
[U]::SetProcessDPIAware() | Out-Null
$b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$env:MACWIN_STATE = "$T\state.txt"
function State($p) { Start-Sleep -m 1200; Get-Content $env:MACWIN_STATE | Where-Object { $_ -match $p } }
function Shot($n) {
  $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  $g = [System.Drawing.Graphics]::FromImage($bmp); $g.CopyFromScreen(0, 0, 0, 0, $bmp.Size); $g.Dispose()
  $bmp.Save("$T\$n.jpg", [System.Drawing.Imaging.ImageFormat]::Jpeg); $bmp.Dispose()
  "SHEET $n"; [Convert]::ToBase64String([IO.File]::ReadAllBytes("$T\$n.jpg"), "InsertLineBreaks"); "END"
}
function MoveTo($x, $y) { [U]::SetCursorPos($x, $y) | Out-Null; [U]::mouse_event(1, 1, 0, 0, 0); Start-Sleep -m 150 }
function Down { [U]::mouse_event(2, 0, 0, 0, 0); Start-Sleep -m 80 }
function Up { [U]::mouse_event(4, 0, 0, 0, 0); Start-Sleep -m 80 }
function Click { Down; Up }
function RClick { [U]::mouse_event(8, 0, 0, 0, 0); Start-Sleep -m 80; [U]::mouse_event(16, 0, 0, 0, 0) }
function Key($k, $mods = @()) {
  foreach ($m in $mods) { [U]::keybd_event($m, 0, 0, 0) }
  [U]::keybd_event($k, 0, 0, 0); Start-Sleep -m 60; [U]::keybd_event($k, 0, 2, 0)
  foreach ($m in $mods) { [U]::keybd_event($m, 0, 2, 0) }
  Start-Sleep -m 100
}
function Fg { $s = New-Object Text.StringBuilder 200; [U]::GetWindowText([U]::GetForegroundWindow(), $s, 200) | Out-Null; "$s" }
function Bars($n) {
  $h = [IntPtr]::Zero; $r = @()
  while (($h = [U]::FindWindowEx(0, $h, "Shell_TrayWnd", $null)) -ne [IntPtr]::Zero) { $p = 0; [U]::GetWindowThreadProcessId($h, [ref]$p) | Out-Null; $r += "$((Get-Process -Id $p).Name) visible=$([U]::IsWindowVisible($h))" }
  # A new process sees the current work area.
  $w = powershell -NoProfile -Command "Add-Type -A System.Windows.Forms; [System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea.ToString()"
  "BARS $n : $($r -join ' | ') work=$w"
}
@'
param($Name)
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$log = "$env:TEMP\live\$Name.log"
$n = New-Object System.Windows.Forms.NotifyIcon
$n.Icon = [System.Drawing.SystemIcons]::Shield; $n.Text = "$Name is running"; $n.Visible = $true
$m = New-Object System.Windows.Forms.ContextMenuStrip
$m.Items.Add("Menu of $Name") | Out-Null; $m.add_Opened({ "menu" | Add-Content $log }); $n.ContextMenuStrip = $m
$n.add_MouseClick({ "click $($_.Button)" | Add-Content $log })
$n.add_MouseDoubleClick({ "double" | Add-Content $log })
[System.Windows.Forms.Application]::Run()
'@ | Set-Content "$T\app.ps1"
function App($n) { Start-Process powershell "-NoProfile -WindowStyle Hidden -Sta -File `"$T\app.ps1`" $n" }
"Screen $b"; Bars "before"
App "Early"; Start-Process notepad; Start-Sleep 6
$mac = Start-Process $Exe -PassThru -RedirectStandardError "$T\stderr.txt"
Start-Sleep 9; Bars "running"
App "Late"; Start-Sleep 5
State "^(tray|display|volume|panel|menubar)"
$x = [int]((State "^menubar Background") -replace ".*x=", "")
MoveTo $x 14; Click; Start-Sleep 1
State "^panel"; Shot "panel"
# Rows are 44 px high, the list starts 34 px below the panel's top edge.
$all = @(Get-Content $env:MACWIN_STATE | Where-Object { $_ -match "^tray name" -and $_ -match "hidden=false" })
$i = 0; for ($k = 0; $k -lt $all.Count; $k++) { if ($all[$k] -match "Early is") { $i = $k } }
$y = 22 + 14 + 34 + 22 + 44 * $i
"Early is row $i at $x,$y"
MoveTo ([Math]::Min($x, $b.Width - 170)) $y; Click; Start-Sleep -m 900; "LOG left: $(Get-Content $T\Early.log)"
Click; Click; Start-Sleep 1; "LOG double: $(Get-Content $T\Early.log)"; State "^panel"
MoveTo $x 14; Click; Start-Sleep 1; MoveTo ([Math]::Min($x, $b.Width - 170)) $y; RClick; Start-Sleep 1
"LOG right: $(Get-Content $T\Early.log)"; Shot "menu"
MoveTo 600 500; Click; Start-Sleep 1; Shot "menu_closed"; State "^panel"
"--- app quits without removing its icon"
Get-CimInstance Win32_Process | Where-Object CommandLine -match "app.ps1.* Late" | ForEach-Object { Stop-Process $_.ProcessId -Force }
State "^tray"
"--- keyboard focus"
"before: $(Fg)"; Key 0x43 @(0x11, 0x12); Start-Sleep -m 600; "open: $(Fg)"; State "^panel"; Key 0x1B; Start-Sleep -m 700; "closed: $(Fg)"
"--- widget grid"
MoveTo 100 120; Down; foreach ($i in 1..12) { MoveTo (100 + $i * 42) (120 + $i * 3) }; Shot "drag"; Up; Start-Sleep 1
(Get-Content "$env:APPDATA\MacWin\config.toml" -Raw) -match '(?s)kind = "clock".{0,60}' | Out-Null; $Matches[0]
"--- settings by keyboard"
MoveTo 25 14; Click; Start-Sleep -m 600; MoveTo 80 98; Shot "menu_sys"; Click; Start-Sleep 1; "window: $(Fg)"
foreach ($k in 1..3) { Key 0x28 }; foreach ($k in 1..5) { Key 0x27 }; Start-Sleep 1; Shot "settings"
Select-String "^(vibrancy|shadow|blur|opacity)" "$env:APPDATA\MacWin\config.toml" | Select-Object -First 4 | ForEach-Object Line
Key 0x1B
"--- explorer restarts"
Stop-Process -Name explorer -Force; Start-Sleep 8
if (-not (Get-Process explorer -ErrorAction SilentlyContinue)) { "explorer did not come back by itself"; Start-Process explorer; Start-Sleep 6 }
Bars "after restart"; State "^tray"
"Desktop window: $([U]::FindWindowEx(0, 0, 'Progman', $null) -ne [IntPtr]::Zero)"
"Alive: $(-not $mac.HasExited)"; & $Exe --quit; Start-Sleep 3
"Quit cleanly: $($mac.HasExited) $($mac.ExitCode)"; Bars "after quit"; Shot "end"
Get-Content "$T\stderr.txt"

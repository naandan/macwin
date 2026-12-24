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
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class AB {
  [StructLayout(LayoutKind.Sequential)] public struct D { public int cb; public IntPtr h; public uint cbk, edge; public int l, t, r, b; public IntPtr lp; }
  [DllImport("shell32.dll")] public static extern UIntPtr SHAppBarMessage(uint m, ref D d);
  public static string Pos() { var d = new D(); d.cb = Marshal.SizeOf(d); var r = SHAppBarMessage(5, ref d); return r + " edge " + d.edge + " " + d.l + "," + d.t + "," + d.r + "," + d.b; }
}
"@
"taskbar pos: $([AB]::Pos())"
$cfg = "$env:APPDATA\MacWin\config.toml"
function Run { Start-Process $Exe -PassThru -WindowStyle Hidden -RedirectStandardError "$T\stderr.txt" }
$mac = Run; Start-Sleep 6; Bars "tray on"; "taskbar pos: $([AB]::Pos())"
"--- another program reserves 100 px on the left"
$f = New-Object System.Windows.Forms.Form; $f.Show()
$d = New-Object AB+D; $d.cb = [Runtime.InteropServices.Marshal]::SizeOf($d); $d.h = $f.Handle; $d.cbk = 0x8100
"new $([AB]::SHAppBarMessage(0, [ref]$d))"
$d.edge = 0; $d.l = 0; $d.t = 0; $d.r = 100; $d.b = 768
"query $([AB]::SHAppBarMessage(2, [ref]$d)) $($d.l),$($d.t),$($d.r),$($d.b)"; "set $([AB]::SHAppBarMessage(3, [ref]$d))"; Bars "with left bar"
"remove $([AB]::SHAppBarMessage(1, [ref]$d))"; $f.Close(); Bars "without left bar"
& $Exe --quit; Start-Sleep 3; Bars "quit"
(Get-Content $cfg -Raw) -replace "show_background = true", "show_background = false" | Set-Content $cfg
$mac = Run; Start-Sleep 6; Bars "tray off"; "taskbar pos: $([AB]::Pos())"
& $Exe --quit; Start-Sleep 3
(Get-Content $cfg -Raw) -replace "show_background = false", "show_background = true" | Set-Content $cfg
App "Early"
$mac = Run; Start-Sleep 7
(New-Object -ComObject Shell.Application).MinimizeAll(); Start-Sleep 2
"--- widget grid"
MoveTo 100 120; Down; foreach ($i in 1..12) { MoveTo (100 + $i * 42) (120 + $i * 3) }; Shot "drag"; Up; Start-Sleep 1
(Get-Content "$env:APPDATA\MacWin\config.toml" -Raw) -match '(?s)kind = "clock".{0,60}' | Out-Null; $Matches[0]
"--- settings by keyboard"
MoveTo 25 14; Click; Start-Sleep -m 600; MoveTo 80 98; Shot "menu_sys"; Click; Start-Sleep 1; "window: $(Fg)"
foreach ($k in 1..3) { Key 0x28 }; foreach ($k in 1..5) { Key 0x27 }; Start-Sleep 1; Shot "settings"
(Get-Content $cfg -Raw) -match "(?s)\[glass.menus\].{0,40}" | Out-Null; $Matches[0]
Key 0x1B
"--- explorer restarts"
Stop-Process -Name explorer -Force; Start-Sleep 14
if (-not (Get-Process explorer -ErrorAction SilentlyContinue)) { "explorer did not come back by itself"; Start-Process explorer; Start-Sleep 6 }
Bars "after restart"; "taskbar pos: $([AB]::Pos())"; State "^tray"
"Desktop window: $([U]::FindWindowEx(0, 0, 'Progman', 'Program Manager') -ne [IntPtr]::Zero)"
"Alive: $(-not $mac.HasExited)"; & $Exe --quit; Start-Sleep 3
"Quit cleanly: $($mac.HasExited) $($mac.ExitCode)"; Bars "after quit"; Shot "end"
Get-Content "$T\stderr.txt"

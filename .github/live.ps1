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
Add-Type @"
using System; using System.Text; using System.Collections.Generic; using System.Threading; using System.Diagnostics; using System.Runtime.InteropServices;
public static class V {
  [StructLayout(LayoutKind.Sequential)] public struct P { public int x, y; }
  [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(P p);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr h, uint f);
  [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr h, int c);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int t, bool r);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
  static Thread th; static volatile bool stop; static string res;
  // How long was something else than a widget seen at the spot?
  public static void Watch(int x, int y) {
    stop = false; th = new Thread(() => {
      var w = Stopwatch.StartNew(); double gone = -1, total = 0, worst = 0; int gaps = 0; string who = "", lastc = ""; var ids = new HashSet<IntPtr>(); int n = 0;
      while (!stop) { n++;
        var h = WindowFromPoint(new P { x = x, y = y }); var s = new StringBuilder(80); GetWindowText(h, s, 80);
        double t = w.Elapsed.TotalMilliseconds;
        if (s.ToString() == "MacWin Widget") { ids.Add(h); if (gone >= 0) { who += "@" + gone.ToString("0") + "+" + (t - gone).ToString("0") + " "; total += t - gone; worst = Math.Max(worst, t - gone); gone = -1; } }
        else { if (gone < 0) { gone = t; gaps++; lastc = ""; } var c = new StringBuilder(80); GetClassName(GetAncestor(h, 2), c, 80); if (c.ToString() != lastc) { lastc = c.ToString(); who += lastc + "[" + s + "]" + t.ToString("0") + " "; } }
        Thread.Sleep(1); }
      if (gone >= 0) { total += w.Elapsed.TotalMilliseconds - gone; who += " (still)"; }
      res = "gaps=" + gaps + " total=" + total.ToString("0") + "ms worst=" + worst.ToString("0") + "ms windows=" + ids.Count + " samples=" + n + " last=" + who; });
    th.Start();
  }
  public static string Stop() { stop = true; th.Join(); return res; }
}
"@
function Sheet($n) { "SHEET $n"; [Convert]::ToBase64String([IO.File]::ReadAllBytes("$T\$n.jpg"), "InsertLineBreaks"); "END" }
function Burst($n) {
  $l = @(foreach ($i in 1..12) { New-Object System.Drawing.Bitmap 1024, 768 }); $sw = [Diagnostics.Stopwatch]::StartNew(); $at = @()
  foreach ($x in $l) { $g = [System.Drawing.Graphics]::FromImage($x); $g.CopyFromScreen(0, 0, 0, 0, $x.Size); $g.Dispose(); $at += $sw.ElapsedMilliseconds; Start-Sleep -m 5 }
  $o = New-Object System.Drawing.Bitmap 2048, 1152; $g = [System.Drawing.Graphics]::FromImage($o)
  foreach ($i in 0..11) { $g.DrawImage($l[$i], ($i % 4) * 512, [Math]::Floor($i / 4) * 384, 512, 384) }
  $g.Dispose(); $o.Save("$T\$n.jpg", [System.Drawing.Imaging.ImageFormat]::Jpeg); "at $at"; Sheet $n
}

"Screen $b"
(New-Object -ComObject Shell.Application).MinimizeAll(); Start-Sleep 1
$mac = Start-Process $Exe -PassThru -WindowStyle Hidden -RedirectStandardError "$T\err.txt"; Start-Sleep 9
State "^keys"
"a" > "$T\one.txt"; "b" > "$T\two.txt"
$n1 = Start-Process notepad "$T\one.txt" -PassThru; Start-Sleep 3
$n2 = Start-Process notepad "$T\two.txt" -PassThru; Start-Sleep 2
$c = Start-Process charmap -PassThru; Start-Sleep 2
foreach ($q in @(@($n1, 60, 60), @($n2, 260, 160), @($c, 480, 90))) { $q[0].Refresh(); [V]::MoveWindow($q[0].MainWindowHandle, $q[1], $q[2], 460, 380, $true) | Out-Null }
"front at start: $(Fg)"
"--- quick alt+tab"
Key 0x09 @(0x12); Start-Sleep 1; "front: $(Fg)"
Key 0x09 @(0x12); Start-Sleep 1; "front: $(Fg)"
"--- held alt+tab"
[U]::keybd_event(0x12, 0, 0, 0); Key 0x09; Start-Sleep -m 700; State "^switcher"; Shot "switcher"; Key 0x09; State "^switcher"
Key 0x1B; Start-Sleep -m 300; "after esc: $(Fg)"; [U]::keybd_event(0x12, 0, 2, 0); Start-Sleep -m 500; "released: $(Fg)"
[U]::keybd_event(0x12, 0, 0, 0); Key 0x09; Start-Sleep -m 500; [U]::keybd_event(0x12, 0, 2, 0); Start-Sleep 1; "held then released: $(Fg)"
[V]::SetForegroundWindow($n1.MainWindowHandle) | Out-Null; Start-Sleep -m 500; "same app from: $(Fg)"; Key 0xC0 @(0x12); Start-Sleep 1; "alt+backtick: $(Fg)"
"--- mission, ctrl+alt+up"
Key 0x26 @(0x11, 0x12); Start-Sleep 1; $m = State "^mission"; $m; Shot "mission"
$l = $m | Where-Object { $_ -match "one" } | Select-Object -First 1
if ($l -match 'at=(-?\d+),(-?\d+)') { MoveTo ([int]$Matches[1]) ([int]$Matches[2]); Start-Sleep -m 300; Click; Start-Sleep -m 60; Burst "back"; Start-Sleep 1; "clicked one: $(Fg)" }
"--- win+tab"
Key 0x09 @(0x5B); Start-Sleep 2; State "^mission w"; "front: $(Fg)"; Shot "wintab"; Key 0x1B; Start-Sleep 1; "after esc: $(Fg)"
"--- new desktop"
Key 0x26 @(0x11, 0x12); Start-Sleep 1; $r = Get-ItemProperty "HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\VirtualDesktops"; "ids $($r.VirtualDesktopIDs.Length)"; Key 0x1B; Start-Sleep 1
Key 0x44 @(0x5B, 0x11); Start-Sleep 2; Key 0x26 @(0x11, 0x12); Start-Sleep 1; State "^mission"; Shot "desk2"; Key 0x1B; Start-Sleep 1
& $Exe --quit; Start-Sleep 3; "Quit cleanly: $($mac.HasExited) $($mac.ExitCode)"
Get-Content "$T\err.txt"

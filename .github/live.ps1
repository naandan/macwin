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
Add-Type -ReferencedAssemblies System.Drawing.Common, System.Drawing.Primitives, System.Collections, System.Threading.Thread, System.Runtime @"
using System; using System.Text; using System.Drawing; using System.Collections.Generic; using System.Threading; using System.Diagnostics; using System.Runtime.InteropServices;
public static class V {
  [StructLayout(LayoutKind.Sequential)] public struct P { public int x, y; }
  [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(P p);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr h, int c);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int t, bool r);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
  static Thread th; static volatile bool stop; static string res;
  // How long was something else than a widget seen at the spot?
  public static void Watch(int x, int y) {
    stop = false; th = new Thread(() => {
      var w = Stopwatch.StartNew(); double gone = -1, total = 0, worst = 0; int gaps = 0; string who = ""; var ids = new HashSet<IntPtr>(); int n = 0;
      while (!stop) { n++;
        var h = WindowFromPoint(new P { x = x, y = y }); var s = new StringBuilder(80); GetWindowText(h, s, 80);
        double t = w.Elapsed.TotalMilliseconds;
        if (s.ToString() == "MacWin Widget") { ids.Add(h); if (gone >= 0) { total += t - gone; worst = Math.Max(worst, t - gone); gone = -1; } }
        else if (gone < 0) { gone = t; gaps++; who = s.ToString(); }
        Thread.Sleep(1); }
      if (gone >= 0) { total += w.Elapsed.TotalMilliseconds - gone; who += " (still)"; }
      res = "gaps=" + gaps + " total=" + total.ToString("0") + "ms worst=" + worst.ToString("0") + "ms windows=" + ids.Count + " samples=" + n + " last=" + who; });
    th.Start();
  }
  public static string Stop() { stop = true; th.Join(); return res; }
  public static string Burst(int w, int h, int n, int gap, string file) {
    var l = new List<Bitmap>(); var t = Stopwatch.StartNew(); var at = "";
    for (int i = 0; i < n; i++) { var b = new Bitmap(w, h); using (var g = Graphics.FromImage(b)) g.CopyFromScreen(0, 0, 0, 0, b.Size); l.Add(b); at += t.ElapsedMilliseconds + " "; Thread.Sleep(gap); }
    var o = new Bitmap(w / 2 * 4, h / 2 * ((n + 3) / 4)); using (var g = Graphics.FromImage(o)) for (int i = 0; i < n; i++) g.DrawImage(l[i], i % 4 * (w / 2), i / 4 * (h / 2), w / 2, h / 2);
    o.Save(file, System.Drawing.Imaging.ImageFormat.Jpeg); return at;
  }
}
"@
function Sheet($n) { "SHEET $n"; [Convert]::ToBase64String([IO.File]::ReadAllBytes("$T\$n.jpg"), "InsertLineBreaks"); "END" }
function Blinks($name, $exe) {
  $p = Start-Process $exe -PassThru -RedirectStandardError "$T\err_$name.txt"; Start-Sleep 9
  $h = [V]::FindWindow("MacWinLayer", "MacWin Host")
  [V]::Watch(100, 100); Start-Sleep 5; "$name idle       : $([V]::Stop())"
  [V]::Watch(100, 100); foreach ($i in 1..4) { Key 0x44 @(0x5B); Start-Sleep -m 1800 }; "$name show desktop: $([V]::Stop())"
  [V]::Watch(100, 100); foreach ($i in 1..3) { [V]::PostMessage($h, 0x8000 + 21, 213, 0) | Out-Null; Start-Sleep 2 }; "$name rebuild    : $([V]::Stop())"
  $p
}
"Screen $b"
(New-Object -ComObject Shell.Application).MinimizeAll(); Start-Sleep 1
Invoke-WebRequest "https://github.com/naandan/macwin/releases/download/v1.1.0/$((Invoke-RestMethod https://api.github.com/repos/naandan/macwin/releases/tags/v1.1.0).assets.name | Where-Object { $_ -match 'x64.*zip$' })" -OutFile "$T\old.zip"
Expand-Archive "$T\old.zip" "$T\old" -Force; $old = (Get-ChildItem "$T\old" -Recurse -Filter macwin.exe)[0].FullName
$r = Blinks "old" $old; $r[0..2]; & $old --quit; Start-Sleep 3
$r = Blinks "new" $Exe; $r[0..2]; $mac = $r[-1]
"--- genie"
$note = Start-Process notepad -PassThru; Start-Sleep 4
$h = (Get-Process notepad | Where-Object MainWindowHandle -ne 0)[0].MainWindowHandle
[V]::MoveWindow($h, 180, 90, 640, 430, $true) | Out-Null; [V]::SetForegroundWindow($h) | Out-Null; Start-Sleep 2
State "^genie"
[V]::ShowWindowAsync($h, 6) | Out-Null; "at $([V]::Burst(1024, 768, 12, 5, "$T\min.jpg"))"; Sheet "min"; State "^genie"
$d = [int]((State "^dock.*Notepad|^item.*Notepad") -replace '.*x=(\d+).*', '$1'); "dock x=$d"
if ($d) { MoveTo $d 730; Start-Sleep -m 600; Click; "at $([V]::Burst(1024, 768, 12, 5, "$T\open.jpg"))"; Sheet "open"; "front: $(Fg)"; State "^genie" }
"--- meter"; State "^speed"; Invoke-WebRequest "https://github.com/naandan/macwin/releases/download/v1.1.0/SHA256SUMS" -OutFile "$T\x" -ErrorAction SilentlyContinue
MoveTo 512 10; Start-Sleep 2; Shot "notch"
Bars "running"; & $Exe --quit; Start-Sleep 3; "Quit cleanly: $($mac.HasExited) $($mac.ExitCode)"; Bars "after quit"
Get-Content "$T\err_new.txt"

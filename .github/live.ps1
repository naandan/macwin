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
$pics = [Environment]::GetFolderPath("MyPictures"); New-Item -ItemType Directory -Force $pics, "$T\files", "$env:APPDATA\MacWin" | Out-Null
$im = New-Object System.Drawing.Bitmap 900, 600; $g = [System.Drawing.Graphics]::FromImage($im); $g.Clear([System.Drawing.Color]::Coral); $g.FillEllipse([System.Drawing.Brushes]::Teal, 200, 100, 400, 400); $g.Dispose(); $im.Save("$pics\p.png"); $im.Save("$T\files\a.png")
"hello from quick look`r`nbaris kedua" | Set-Content "$T\files\b.txt"
[IO.File]::WriteAllBytes("$T\files\c.pdf", [Convert]::FromBase64String("JVBERi0xLjQKJSBjcmVhdGVkIGJ5IFBpbGxvdyBQREYgZHJpdmVyCjMgMCBvYmo8PAovVHlwZSAvQ2F0YWxvZwovUGFnZXMgNCAwIFIKPj5lbmRvYmoKNCAwIG9iajw8Ci9UeXBlIC9QYWdlcwovQ291bnQgMQovS2lkcyBbIDEgMCBSIF0KPj5lbmRvYmoKNSAwIG9iajw8Ci9UeXBlIC9YT2JqZWN0Ci9TdWJ0eXBlIC9JbWFnZQovV2lkdGggMzAwCi9IZWlnaHQgNDAwCi9GaWx0ZXIgL0RDVERlY29kZQovQml0c1BlckNvbXBvbmVudCA4Ci9Db2xvclNwYWNlIC9EZXZpY2VSR0IKL0xlbmd0aCA1MTQzCj4+c3RyZWFtCv/Y/+AAEEpGSUYAAQEAAAEAAQAA/9sAQwAIBgYHBgUIBwcHCQkICgwUDQwLCwwZEhMPFB0aHx4dGhwcICQuJyAiLCMcHCg3KSwwMTQ0NB8nOT04MjwuMzQy/9sAQwEJCQkMCwwYDQ0YMiEcITIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIy/8AAEQgBkAEsAwEiAAIRAQMRAf/EAB8AAAEFAQEBAQEBAAAAAAAAAAABAgMEBQYHCAkKC//EALUQAAIBAwMCBAMFBQQEAAABfQECAwAEEQUSITFBBhNRYQcicRQygZGhCCNCscEVUtHwJDNicoIJChYXGBkaJSYnKCkqNDU2Nzg5OkNERUZHSElKU1RVVldYWVpjZGVmZ2hpanN0dXZ3eHl6g4SFhoeIiYqSk5SVlpeYmZqio6Slpqeoqaqys7S1tre4ubrCw8TFxsfIycrS09TV1tfY2drh4uPk5ebn6Onq8fLz9PX29/j5+v/EAB8BAAMBAQEBAQEBAQEAAAAAAAABAgMEBQYHCAkKC//EALURAAIBAgQEAwQHBQQEAAECdwABAgMRBAUhMQYSQVEHYXETIjKBCBRCkaGxwQkjM1LwFWJy0QoWJDThJfEXGBkaJicoKSo1Njc4OTpDREVGR0hJSlNUVVZXWFlaY2RlZmdoaWpzdHV2d3h5eoKDhIWGh4iJipKTlJWWl5iZmqKjpKWmp6ipqrKztLW2t7i5usLDxMXGx8jJytLT1NXW19jZ2uLj5OXm5+jp6vLz9PX29/j5+v/aAAwDAQACEQMRAD8A9/ooooAKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooAKKK+D67sFgvrXN71rW6EylY+8KK+D6K7v7F/v/h/wSfaeR94UV8H0Uf2L/f8Aw/4Ie08j7wor4Poo/sX+/wDh/wAEPaeR94UV8H0Uf2L/AH/w/wCCHtPI+8KK+D6KP7F/v/h/wQ9p5H3hRXwfRR/Yv9/8P+CHtPI+8KK+D6KP7F/v/h/wQ9p5H3hRXwfRR/Yv9/8AD/gh7TyPvCivg+ij+xf7/wCH/BD2nkfeFFfB9FH9i/3/AMP+CHtPI+8KK+D6KP7F/v8A4f8ABD2nkfeFFfB9FH9i/wB/8P8Agh7TyPvCivg+ij+xf7/4f8EPaeR94UV80/s8/wDI/wB//wBguT/0bFX0tXmYvD/V6ns73Li7q4UUUVzDCiiigAooooAKKKKACvg+vvCvg+vcyX7fy/UzqdAooor3TIKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooA9a/Z5/5H+//wCwXJ/6Nir6Wr5p/Z5/5H+//wCwXJ/6Nir6Wr5jNf8AeH6I2hsFFFFeaWFFFFABRRRQAUUUUAFfB9feFfB9e5kv2/l+pnU6BRRRXumQUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQB61+zz/yP9/8A9guT/wBGxV9LV80/s8/8j/f/APYLk/8ARsVfS1fMZr/vD9EbQ2CiiivNLCiiigAooooAKKKKACvg+vvCvg+vcyX7fy/UzqdAooor3TIKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooA9a/Z5/wCR/v8A/sFyf+jYq+lq+af2ef8Akf7/AP7Bcn/o2KvpavmM1/3h+iNobBRRRXmlhRRRQAUUUUAFFFFABXwfX3hXwfXuZL9v5fqZ1OgUUUV7pkFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAetfs8/8j/f/wDYLk/9GxV9LV80/s8/8j/f/wDYLk/9GxV9LV8xmv8AvD9EbQ2CiiivNLCiiigAooooAKKKKACvg+vvCsH/AIQjwl/0K+if+C+L/wCJr0MBjI4bmur3t+pEo3Pi2ivtL/hCPCX/AEK+if8Agvi/+Jo/4Qjwl/0K+if+C+L/AOJr0P7Zh/KyfZs+LaK+0v8AhCPCX/Qr6J/4L4v/AImj/hCPCX/Qr6J/4L4v/iaP7Zh/Kw9mz4tor7S/4Qjwl/0K+if+C+L/AOJo/wCEI8Jf9Cvon/gvi/8AiaP7Zh/Kw9mz4tor7S/4Qjwl/wBCvon/AIL4v/iaP+EI8Jf9Cvon/gvi/wDiaP7Zh/Kw9mz4tor7S/4Qjwl/0K+if+C+L/4mj/hCPCX/AEK+if8Agvi/+Jo/tmH8rD2bPi2ivtL/AIQjwl/0K+if+C+L/wCJo/4Qjwl/0K+if+C+L/4mj+2YfysPZs+LaK+0v+EI8Jf9Cvon/gvi/wDiaP8AhCPCX/Qr6J/4L4v/AImj+2YfysPZs+LaK+0v+EI8Jf8AQr6J/wCC+L/4mj/hCPCX/Qr6J/4L4v8A4mj+2YfysPZs+LaK+0v+EI8Jf9Cvon/gvi/+Jo/4Qjwl/wBCvon/AIL4v/iaP7Zh/Kw9mz4tor7S/wCEI8Jf9Cvon/gvi/8AiaP+EI8Jf9Cvon/gvi/+Jo/tmH8rD2bPi2ivtL/hCPCX/Qr6J/4L4v8A4mj/AIQjwl/0K+if+C+L/wCJo/tmH8rD2bPi2ivtL/hCPCX/AEK+if8Agvi/+Jo/4Qjwl/0K+if+C+L/AOJo/tmH8rD2bPi2ivtL/hCPCX/Qr6J/4L4v/iaP+EI8Jf8AQr6J/wCC+L/4mj+2YfysPZs8H/Z5/wCR/v8A/sFyf+jYq+lqzNO8OaHpFw1xpmjadZTMmxpLa1SNiuQcEqAcZA49hWnXk4zELEVedKxcVZWCiiiuUoKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigAooooAKKKKAPLvgj4u13xfoOp3Ou332uaC6EcbeUke1doOMIo716jXzN8GfiP4d8FaHqVrrM88cs9yJEEcJcFdoHavTP+F9+BP8An7vP/AVqAI/hN4u13xNr3jC21e++0w6fdRx2q+UieWpaUEZVRnhF656V6dNNFbxmSaVI4x1Z2AA/E14h+z9cx3uueOLqEkxT3MEiEjB2s05H861Z/AGq+NPiBquo+OYpU8PWhKaZaLdgI65IDHY2V4GTnBywGcDFAHrFvdW93H5ltPFMnTdG4YfmK8k/aO/5J5p//YVj/wDRUtcx4l0zS/hp8SfCt74PujDbahP5N3aR3JlQqHQEHJJ5DnrnBGRXT/tHf8k80/8A7Csf/oqWgD1TSP8AkC2H/XvH/wCgipJ7+ztpBHcXcETt0WSQKT+BNeafE3xne+FPh7pNtpLFNV1RI7eB1+8i7BuZfflQP97Pal0b4F+F00tT4giuNV1aZd1zdSXUg+c9du1hxnuck0AepAgjI5FFeIaFLffCz4rWnhBr6e68N6uoNms7bjA5JAA/4EMHHBDA9a9voA8o+MnivxH4d1LwtZeHtTFi2pTSxSsYI5ASDEFPzqcY3np61Zbw18WkUtH4+0+Vx0STTY1Un0JCZFc58f7iK017wLczvshhuppJGwThQ0BJwPauvl+OHw9jjZl11pCBkItnPk+wygH60AQ/Dvx/qms67qfhTxPaQ2+vacCzNDwkyAgE47H5lPHBBzgYrndY8Q+OdW+NOq+EdC8SR6bawQpLEJLOKUKPJjYjJUk5LE9ad8NLK/8AFHxP1z4hS2M1lplzF5NmJl2tLwihsdwFTk9MngnBqPS/+TrNb/68l/8ARENAG3Po3xh02M3Nt4p0nV3QZ+yz2aQ7/YFVHP1I+tbHw9+IsfjL7Xp19ZnTtesDturNj6HBZc84zwQemR1zmu5rxLWkGjftQ6NLajb/AGlZg3Cr/FlZE5/79qfwoA1vjJ4r8R+HdS8LWXh7UxYtqU0sUrGCOQEgxBT86nGN56etWv8AhF/iv/0UOz/8FcX/AMRXNftA3C2mueB7lkd1huZ5CkYyzANAcAdzXS/8Ls0v/oVfFv8A4Ll/+OUAdN4Q0vxZpv2z/hKPEUOseZs+z+XapD5WN27O0DOcr+VdPWP4Z8RQ+KNHXUoLK+s0Z2Tyr6IRyDHfAJ4/GtigAooooAKKKKACiiigAooooAKKKKACiiigAooooAKKKKACiiigDxP9mz/kVtZ/6/V/9AFe2Vy3gjwHpfgGwurPSri8mjuJRK5unViCBjjaq8V1NAHifwJ/5Gnx/wD9fsX/AKHPWb4E0uL4xazres+Lbu5ube1nCW+lrO0cUSnJGQpB6DHGCSDnNeq+E/Ael+Dr/WLzTri8lk1WVZZxcOrBSC5G3aowPnPXPaue1L4N6bLr1xrGh63q2g3NyxaZbCbYrEnJx0IyecZx7CgDzj4oeGvC/hXxv4QstAso7SdrgS3SLKzkqZIwhO4nHR67H9o7/knmn/8AYVj/APRUtar/AAR8OTJbPc6hq819DcfaXvnuFaaZ/lwGZlOQNowPc8113i7wjpfjXRDpWrLL5AkEqPC+10cAgEEgjoSOQetAHlPxptZ4vDPgvxBHGZYNMlTzQv8AtrGQT7Zjx+Ir2nTtQtdW0631CxmWa1uIxJFIp4YGsbRvBWlaR4Tbw07XGo6c4ZWW/cSMVP8ADkAYAxxgcVyK/BW2sTJFonizxFpVlKSWtLe7ITn0xj9cmgDA8aTJ4o/aA8LaXpzCVtIZZ7p05EZV/MKk+wVR9Wx1r3CuW8HfD/QvBEMw0uKSS5n/ANdd3Db5ZO+CcAAZ7ACupoA8S+PCq/ibwCrAFTeSggjgjfBXsK6TpqMGTT7RWHQiFQf5VheLPAel+Mb/AEe81G4vIpNKlaWAW7qoYkoTu3Kcj5B0x3rqaACvE9L/AOTrNb/68l/9EQ17ZXnviD4P6J4h8U3fiKXVdbs765Ch/sVwkagKioAPkJ6KO9AHeXV1b2NrJc3c8cEES7nllYKqj1JPSvF/CRb4h/G688Y28b/2JpEZtrWVlIErbSoxn/edvbK5610K/A3w1JKjajqWvanGpz5V5fblP/fKg/rXoWm6ZY6PYRWGnWsVraxDCRRLtUf/AF/egDx747f8jT4A/wCv2X/0OCvbK5bxZ4D0vxjf6PeajcXkUmlStLALd1UMSUJ3blOR8g6Y711NABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQAUUUUAFFFFABRRRQB//9kKZW5kc3RyZWFtCmVuZG9iagoxIDAgb2JqPDwKL1Jlc291cmNlcyA8PAovUHJvY1NldCBbIC9QREYgL0ltYWdlQyBdCi9YT2JqZWN0IDw8Ci9pbWFnZSA1IDAgUgo+Pgo+PgovTWVkaWFCb3ggWyAwIDAgMzAwLjAgNDAwLjAgXQovQ29udGVudHMgMiAwIFIKL1R5cGUgL1BhZ2UKL1BhcmVudCA0IDAgUgo+PmVuZG9iagoyIDAgb2JqPDwKL0xlbmd0aCA0Nwo+PnN0cmVhbQpxIDMwMC4wMDAwMDAgMCAwIDQwMC4wMDAwMDAgMCAwIGNtIC9pbWFnZSBEbyBRCgplbmRzdHJlYW0KZW5kb2JqCjYgMCBvYmo8PAovVGl0bGUgKP7/AHQpCi9DcmVhdGlvbkRhdGUgKEQ6MjAyNjEyMjUxMzE1MDdaKQovTW9kRGF0ZSAoRDoyMDI2MTIyNTEzMTUwN1opCj4+ZW5kb2JqCnhyZWYKMCA3CjAwMDAwMDAwMDAgNjU1MzYgZiAKMDAwMDAwNTQ1MyAwMDAwMCBuIAowMDAwMDA1NjE1IDAwMDAwIG4gCjAwMDAwMDAwNDAgMDAwMDAgbiAKMDAwMDAwMDA4NyAwMDAwMCBuIAowMDAwMDAwMTQ0IDAwMDAwIG4gCjAwMDAwMDU3MTAgMDAwMDAgbiAKdHJhaWxlcgo8PAovUm9vdCAzIDAgUgovU2l6ZSA3Ci9JbmZvIDYgMCBSCj4+CnN0YXJ0eHJlZgo1ODA2CiUlRU9G"))
"Catatan pertama" | Set-Content "$env:APPDATA\MacWin\notes.txt"
$w = foreach ($k in @(@("music", 24, 52), @("photo", 200, 52), @("notes", 24, 228), @("clock", 200, 228))) { "[[widgets]]`nkind = `"$($k[0])`"`nx = $($k[1]).0`ny = $($k[2]).0`n" }
"version = 4`n[windows]`ntop_right = `"mission`"`n$($w -join "`n")" | Set-Content "$env:APPDATA\MacWin\config.toml"
$mac = Start-Process $Exe -PassThru -WindowStyle Hidden -RedirectStandardError "$T\err.txt"; Start-Sleep 9
State "^keys"; Shot "desk"
"a" > "$T\one.txt"; "b" > "$T\two.txt"
$n1 = Start-Process notepad "$T\one.txt" -PassThru; Start-Sleep 2
$n2 = Start-Process notepad "$T\two.txt" -PassThru; Start-Sleep 2
$c = Start-Process charmap -PassThru; Start-Sleep 2
foreach ($q in @(@($n1, 60, 60), @($n2, 260, 160), @($c, 480, 90))) { $q[0].Refresh(); [V]::MoveWindow($q[0].MainWindowHandle, $q[1], $q[2], 460, 380, $true) | Out-Null }
"front at start: $(Fg)"
"--- native alt+tab"
Key 0x09 @(0x12); Start-Sleep 1; "front: $(Fg)"
[U]::keybd_event(0x12, 0, 0, 0); Key 0x09; Start-Sleep 1; "holding: $(Fg)"; Shot "native"; [U]::keybd_event(0x12, 0, 2, 0); Start-Sleep 1
"--- win+tab"
Key 0x09 @(0x5B); Start-Sleep 1; State "^mission w"; Key 0x27; Key 0x0D; Start-Sleep 1; "picked: $(Fg)"; State "^mission w"
"--- quick look"
explorer "$T\files"; Start-Sleep 4
Key 0x28; Key 0x23; Start-Sleep -m 500; Key 0x20; Start-Sleep 2; State "^look"; Shot "pdf"; Key 0x1B; Start-Sleep -m 400
"rename"; Key 0x71; Start-Sleep -m 500; Key 0x58; Key 0x20; Key 0x59; Key 0x0D; Start-Sleep 1; (Get-ChildItem "$T\files").Name -join "|"
(New-Object -ComObject Shell.Application).MinimizeAll(); Start-Sleep 2; Shot "desk2"
"desktop icon"; [V]::SetForegroundWindow([V]::FindWindow("Progman", $null)) | Out-Null; Start-Sleep -m 500; Key 0x24; Key 0x20; Start-Sleep 2; "front: $(Fg)"; State "^look"; Key 0x1B
& $Exe --quit; Start-Sleep 3; "Quit cleanly: $($mac.HasExited) $($mac.ExitCode)"
Get-Content "$T\err.txt"

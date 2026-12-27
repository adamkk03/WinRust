# Probe what another process can read and set on a window's title bar (no injection).
#   project\scripts\probe-caption.ps1 "BFX test window" [-Dark]
param([Parameter(Mandatory)][string]$Title, [switch]$Dark)
Add-Type @"
using System; using System.Runtime.InteropServices; using System.Text;
public static class BfxProbe {
 [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
 public delegate bool EnumProc(IntPtr h, IntPtr l);
 [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc f, IntPtr l);
 [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
 [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
 [DllImport("dwmapi.dll")] public static extern int DwmSetWindowAttribute(IntPtr h, int a, ref int v, int s);
 [DllImport("dwmapi.dll")] public static extern int DwmGetWindowAttribute(IntPtr h, int a, out RECT v, int s);
 [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref POINT p);
 [DllImport("user32.dll")] public static extern bool GetTitleBarInfo(IntPtr h, ref TBI t);
 [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int cx, int cy, uint f);
 [DllImport("user32.dll")] public static extern bool RedrawWindow(IntPtr h, IntPtr r, IntPtr g, uint f);
 [DllImport("user32.dll")] public static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
 [DllImport("user32.dll")] public static extern IntPtr SendMessageTimeout(IntPtr h, uint m, IntPtr w, ref TBIEX l, uint f, uint t, out IntPtr r);
 public struct RECT { public int L,T,R,B; } public struct POINT { public int X,Y; }
 [StructLayout(LayoutKind.Sequential)] public struct TBI { public int cb; public RECT r; [MarshalAs(UnmanagedType.ByValArray, SizeConst=6)] public int[] st; }
 [StructLayout(LayoutKind.Sequential)] public struct TBIEX { public int cb; public RECT r; [MarshalAs(UnmanagedType.ByValArray, SizeConst=6)] public int[] st; [MarshalAs(UnmanagedType.ByValArray, SizeConst=6)] public RECT[] rc; }
}
"@ -ErrorAction SilentlyContinue
[void][BfxProbe]::SetProcessDPIAware()
$script:h = [IntPtr]::Zero
$cb = [BfxProbe+EnumProc]{ param($w, $l)
    $sb = New-Object Text.StringBuilder 256; [void][BfxProbe]::GetWindowText($w, $sb, 256)
    if ([BfxProbe]::IsWindowVisible($w) -and "$sb" -like "*$Title*") { $script:h = $w; return $false }
    $true }
[void][BfxProbe]::EnumWindows($cb, [IntPtr]::Zero)
if ($script:h -eq [IntPtr]::Zero) { "no window *$Title*"; exit 1 }
$h = $script:h
"hwnd: $h"
$fr = New-Object BfxProbe+RECT; [void][BfxProbe]::DwmGetWindowAttribute($h, 9, [ref]$fr, 16)
"frame: $($fr.L),$($fr.T),$($fr.R),$($fr.B)"
$pt = New-Object BfxProbe+POINT; [void][BfxProbe]::ClientToScreen($h, [ref]$pt)
"client origin: $($pt.X),$($pt.Y)  => non-client top = $($pt.Y - $fr.T) px"
$bb = New-Object BfxProbe+RECT; $hr = [BfxProbe]::DwmGetWindowAttribute($h, 5, [ref]$bb, 16)
"DWMWA_CAPTION_BUTTON_BOUNDS hr=0x{0:X8}: {1},{2},{3},{4}" -f $hr, $bb.L, $bb.T, $bb.R, $bb.B
$t = New-Object BfxProbe+TBI; $t.cb = 44; $t.st = New-Object int[] 6; [void][BfxProbe]::GetTitleBarInfo($h, [ref]$t)
"GetTitleBarInfo: $($t.r.L),$($t.r.T),$($t.r.R),$($t.r.B) states: $(($t.st | ForEach-Object { '0x{0:X}' -f $_ }) -join ' ')"
$x = New-Object BfxProbe+TBIEX; $x.cb = 140; $x.st = New-Object int[] 6; $x.rc = New-Object BfxProbe+RECT[] 6
$res = [IntPtr]::Zero
$ok = [BfxProbe]::SendMessageTimeout($h, 0x033F, [IntPtr]::Zero, [ref]$x, 2, 200, [ref]$res)
"WM_GETTITLEBARINFOEX ok=$ok buttons: " + (($x.rc | ForEach-Object { "$($_.L),$($_.T),$($_.R),$($_.B)" }) -join ' | ')
if ($Dark) {
    $one = 1
    "set DWMWA_USE_IMMERSIVE_DARK_MODE(20) hr: 0x{0:X8}" -f [BfxProbe]::DwmSetWindowAttribute($h, 20, [ref]$one, 4)
    "set attr 19 (pre-20H1) hr: 0x{0:X8}" -f [BfxProbe]::DwmSetWindowAttribute($h, 19, [ref]$one, 4)
    # SWP_NOSIZE|NOMOVE|NOZORDER|NOACTIVATE|FRAMECHANGED, then RDW_FRAME|RDW_INVALIDATE|RDW_UPDATENOW
    "frame changed: " + [BfxProbe]::SetWindowPos($h, [IntPtr]::Zero, 0, 0, 0, 0, 0x37)
    "redraw frame: " + [BfxProbe]::RedrawWindow($h, [IntPtr]::Zero, [IntPtr]::Zero, 0x501)
    # WM_NCACTIVATE off then on: the caption repaints in its (new) colours
    [void][BfxProbe]::SendMessageW($h, 0x86, [IntPtr]0, [IntPtr]0)
    [void][BfxProbe]::SendMessageW($h, 0x86, [IntPtr]1, [IntPtr]0)
    "nc-activate toggled"
}

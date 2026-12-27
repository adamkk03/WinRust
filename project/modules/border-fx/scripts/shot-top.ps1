# Screenshot the top strip (title bar) of every visible window whose title matches, at native resolution.
#   project\modules\border-fx\scripts\shot-top.ps1 "Task Manager"          -> project\scratch\border-fx\top-<n>.png
#   project\modules\border-fx\scripts\shot-top.ps1 "Paint" -Height 60 -Zoom 2
param([Parameter(Mandatory)][string]$Title, [int]$Height = 48, [int]$Zoom = 1)
. (Join-Path $PSScriptRoot "_env.ps1")

Add-Type @"
using System; using System.Runtime.InteropServices; using System.Text;
public static class BfxShot {
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc f, IntPtr l);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("dwmapi.dll")] public static extern int DwmGetWindowAttribute(IntPtr h, int a, out RECT r, int s);
  public struct RECT { public int L, T, R, B; }
}
"@ -ErrorAction SilentlyContinue
[void][BfxShot]::SetProcessDPIAware()
Add-Type -AssemblyName System.Drawing

$found = New-Object System.Collections.ArrayList
$cb = [BfxShot+EnumProc]{ param($h, $l)
    if ([BfxShot]::IsWindowVisible($h) -and -not [BfxShot]::IsIconic($h)) {
        $sb = New-Object Text.StringBuilder 256
        [void][BfxShot]::GetWindowText($h, $sb, 256)
        if ("$sb" -like "*$Title*") { [void]$found.Add(@($h, "$sb")) }
    }
    $true }
[void][BfxShot]::EnumWindows($cb, [IntPtr]::Zero)

$dir = Join-Path (Get-RepoRoot) "project\scratch\border-fx"
New-Item -ItemType Directory -Force $dir | Out-Null
$n = 0
foreach ($f in $found) {
    $r = New-Object BfxShot+RECT
    [void][BfxShot]::DwmGetWindowAttribute($f[0], 9, [ref]$r, 16) # DWMWA_EXTENDED_FRAME_BOUNDS
    $w = $r.R - $r.L + 16; $h = $Height
    $bmp = New-Object System.Drawing.Bitmap $w, $h
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.CopyFromScreen($r.L - 8, $r.T - 8, 0, 0, $bmp.Size)
    if ($Zoom -gt 1) {
        $z = New-Object System.Drawing.Bitmap ($w * $Zoom), ($h * $Zoom)
        $zg = [System.Drawing.Graphics]::FromImage($z); $zg.InterpolationMode = 'NearestNeighbor'; $zg.PixelOffsetMode = 'Half'
        $zg.DrawImage($bmp, 0, 0, $w * $Zoom, $h * $Zoom); $bmp = $z
    }
    $out = (Resolve-Path $dir).Path + "\top-$n.png"
    $bmp.Save($out, [System.Drawing.Imaging.ImageFormat]::Png)
    "$out  <- '$($f[1])' frame $($r.L),$($r.T),$($r.R),$($r.B)"
    $n++
}
if ($n -eq 0) { "no visible window titled *$Title*" }

# Diagnostics: walk the top-level z-order (top first) and list border-fx overlays next to the app windows on screen.
#   project\scripts\zorder.ps1          # overlays + visible, not minimized, titled app windows
#   project\scripts\zorder.ps1 -All     # every visible window
# Run it in a DPI-unaware shell and the rects are scaled (e.g. 1536x960 for 1920x1200 at 125 %).
param([switch]$All)

Add-Type @"
using System; using System.Runtime.InteropServices; using System.Text;
public static class BfxZ {
  [DllImport("user32.dll")] public static extern IntPtr GetTopWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetWindow(IntPtr h, uint c);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr h);
  [DllImport("user32.dll")] public static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern int GetWindowTextLength(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
  [DllImport("dwmapi.dll")] public static extern int DwmGetWindowAttribute(IntPtr h, int a, out int v, int s);
  public struct RECT { public int L, T, R, B; }
}
"@ -ErrorAction SilentlyContinue

$skip = 'Progman', 'WorkerW', 'Shell_TrayWnd', 'topbar'
$fg = [BfxZ]::GetForegroundWindow()
$h = [BfxZ]::GetTopWindow([IntPtr]::Zero)
$i = 0
while ($h -ne [IntPtr]::Zero -and $i -lt 2000) {
    $sb = New-Object Text.StringBuilder 128
    [void][BfxZ]::GetClassName($h, $sb, 128)
    $cls = "$sb"
    $vis = [BfxZ]::IsWindowVisible($h)
    $cloak = 0
    [void][BfxZ]::DwmGetWindowAttribute($h, 14, [ref]$cloak, 4)
    $app = $vis -and -not [BfxZ]::IsIconic($h) -and $cloak -eq 0 -and [BfxZ]::GetWindowTextLength($h) -gt 0 -and $cls -notin $skip
    if ($cls -eq 'WinRustBorderFX' -or $app -or ($All -and $vis)) {
        $r = New-Object BfxZ+RECT
        [void][BfxZ]::GetWindowRect($h, [ref]$r)
        $tag = @()
        if ($h -eq $fg) { $tag += 'FOREGROUND' }
        if ([BfxZ]::IsZoomed($h)) { $tag += 'max' }
        $procId = 0
        [void][BfxZ]::GetWindowThreadProcessId($h, [ref]$procId)
        $pn = (Get-Process -Id $procId -ErrorAction SilentlyContinue).ProcessName
        "{0,4} {1,-30} vis={2,-5} {3},{4},{5},{6} {7} [{8}]" -f $i, $cls, $vis, $r.L, $r.T, $r.R, $r.B, $pn, ($tag -join ',')
    }
    $h = [BfxZ]::GetWindow($h, 2)
    $i++
}

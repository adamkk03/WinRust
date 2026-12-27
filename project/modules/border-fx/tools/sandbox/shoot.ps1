# Full-screen screenshot at native resolution (DPI-aware), to the given path. Used inside Windows Sandbox.
param([Parameter(Mandatory)][string]$Path)
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class BfxDpi { [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern int GetSystemMetrics(int i); }
"@ -ErrorAction SilentlyContinue
[void][BfxDpi]::SetProcessDPIAware()
Add-Type -AssemblyName System.Drawing
$w = [BfxDpi]::GetSystemMetrics(0); $h = [BfxDpi]::GetSystemMetrics(1)
$bmp = New-Object System.Drawing.Bitmap $w, $h
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.CopyFromScreen(0, 0, 0, 0, $bmp.Size)
$bmp.Save($Path, [System.Drawing.Imaging.ImageFormat]::Png)

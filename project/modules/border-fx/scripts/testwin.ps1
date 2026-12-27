# A plain WinForms window with a standard (system-drawn) title bar, in its own process, for testing border-fx.
#   Start-Process powershell -ArgumentList '-NoProfile','-File','project\scripts\testwin.ps1','-Seconds','60'
param([int]$Seconds = 60, [string]$Title = "BFX test window", [int]$X = 300, [int]$Y = 200, [switch]$Top)
Add-Type -AssemblyName System.Windows.Forms
$f = New-Object System.Windows.Forms.Form
$f.Text = $Title
$f.TopMost = [bool]$Top
$f.StartPosition = 'Manual'
$f.Location = New-Object System.Drawing.Point $X, $Y
$f.Size = New-Object System.Drawing.Size 640, 360
$f.BackColor = [System.Drawing.Color]::FromArgb(24, 24, 26)
$t = New-Object System.Windows.Forms.Timer
$t.Interval = $Seconds * 1000
$t.Add_Tick({ $f.Close() })
$t.Start()
[void]$f.ShowDialog()

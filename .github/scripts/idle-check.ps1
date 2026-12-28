# Opens BUA Dive, leaves it alone and reports what it costs: size, time to the window, memory
# and processor use at rest. A picture of the screen goes next to the numbers.
param([Parameter(Mandatory)][string]$Exe, [Parameter(Mandatory)][string]$Name, [string]$Out = 'idle-check')
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
$size = (Get-Item -LiteralPath $Exe).Length / 1MB
# The welcome animation plays once; this marks it as seen.
$data = Join-Path $env:APPDATA 'BUADive-Computer'
New-Item -ItemType Directory -Force $data | Out-Null
Set-Content -LiteralPath (Join-Path $data 'welcome-v1') 'seen'
$clock = [Diagnostics.Stopwatch]::StartNew()
$app = Start-Process -FilePath $Exe -PassThru -RedirectStandardOutput "$Out/$Name.log" -RedirectStandardError "$Out/$Name.err"
$shown = $null
while ($clock.ElapsedMilliseconds -lt 30000 -and -not $app.HasExited) {
    $app.Refresh()
    if ($app.MainWindowHandle -ne 0) { $shown = $clock.ElapsedMilliseconds; break }
    Start-Sleep -Milliseconds 10
}
if ($app.HasExited) { throw "$Name closed by itself with code $($app.ExitCode)" }
Start-Sleep -Seconds 30
$app.Refresh(); $before = $app.TotalProcessorTime.TotalMilliseconds; $from = $clock.ElapsedMilliseconds
Start-Sleep -Seconds 20
$app.Refresh(); $spent = $app.TotalProcessorTime.TotalMilliseconds - $before; $took = $clock.ElapsedMilliseconds - $from
$cpu = 100 * $spent / $took
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$area = [Windows.Forms.SystemInformation]::VirtualScreen
$picture = [Drawing.Bitmap]::new($area.Width, $area.Height)
[Drawing.Graphics]::FromImage($picture).CopyFromScreen($area.Location, [Drawing.Point]::Empty, $area.Size)
$picture.Save((Join-Path (Resolve-Path $Out) "$Name.png"))
$line = '| {0} | {1:N1} MB | {2} ms | {3:N0} MB | {4:N0} MB | {5:N2} % |' -f $Name, $size, $shown, ($app.WorkingSet64 / 1MB), ($app.PrivateMemorySize64 / 1MB), $cpu
Stop-Process -Id $app.Id -Force
$table = "$Out/table.md"
if (-not (Test-Path $table)) {
    '| Version | File | Window after | Memory in use | Private memory | One core at rest |', '|---|---|---|---|---|---|' | Set-Content $table
}
$line | Add-Content $table
Write-Output $line

param(
  [string]$Root = (Join-Path $(if ($env:CLAUDE_TMP_ROOT) { $env:CLAUDE_TMP_ROOT } else { $env:TEMP }) 'wdiag\spike-b'),
  [switch]$Cleanup
)
$ErrorActionPreference = 'Stop'
$tag = 'wdiag-test-locks-'

if ($Cleanup) {
  Get-CimInstance Win32_Process | Where-Object { $_.CommandLine -match [regex]::Escape($tag) -or $_.ExecutablePath -match [regex]::Escape($tag) } |
    ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue; "stopped $($_.ProcessId) $($_.Name)" }
  return
}

$stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$base = Join-Path $Root "$tag$stamp"
$cwdDir = Join-Path $base 'cwd'
$fileDir = Join-Path $base 'file'
$imgDir = Join-Path $base 'image'
New-Item -ItemType Directory -Force $cwdDir, $fileDir, $imgDir | Out-Null
$dataFile = Join-Path $fileDir 'data.txt'
Set-Content $dataFile 'locked'
Copy-Item "$env:WINDIR\System32\PING.EXE" (Join-Path $imgDir 'wdiag-test-ping.exe')

$cwd = Start-Process powershell.exe -WorkingDirectory $cwdDir -WindowStyle Hidden -PassThru `
  -ArgumentList '-NoProfile', '-Command', "`$tag='$base'; Start-Sleep 900"
$file = Start-Process powershell.exe -WorkingDirectory $env:TEMP -WindowStyle Hidden -PassThru `
  -ArgumentList '-NoProfile', '-Command', "`$tag='$base'; `$f=[IO.File]::Open('$dataFile','Open','Read','Read'); Start-Sleep 900"
$img = Start-Process (Join-Path $imgDir 'wdiag-test-ping.exe') -WorkingDirectory $env:TEMP -WindowStyle Hidden -PassThru `
  -ArgumentList '-n', '900', '127.0.0.1'
Start-Sleep -Milliseconds 1500

[ordered]@{
  base = $base
  expected = [ordered]@{ cwd = $cwd.Id; file = $file.Id; image = $img.Id }
} | ConvertTo-Json

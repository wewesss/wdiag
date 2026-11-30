param(
  [ValidateSet('auto', 'manual')][string]$Mode = 'auto',
  [string]$Root = (Join-Path $(if ($env:CLAUDE_TMP_ROOT) { $env:CLAUDE_TMP_ROOT } else { $env:TEMP }) 'wdiag\spike-a'),
  [int]$TimeoutSec = 0,
  [switch]$NoRetry
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$AE = [System.Windows.Automation.AutomationElement]
$Scope = [System.Windows.Automation.TreeScope]
$Walker = [System.Windows.Automation.TreeWalker]::RawViewWalker
if ($TimeoutSec -le 0) { $TimeoutSec = if ($Mode -eq 'auto') { 30 } else { 180 } }

$stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$work = Join-Path $Root "work-$stamp"
$out = Join-Path $Root "out-$stamp"
$srcDir = Join-Path $work 'src'
$dstDir = Join-Path $work 'dst'
$name = "wdiag-test-lock-$stamp"
$target = Join-Path $srcDir $name
New-Item -ItemType Directory -Force $target, $dstDir, $out | Out-Null
Set-Content -Path (Join-Path $target 'package.json') -Value '{"name":"wdiag-test"}'
$created = (Get-Item $target).CreationTime.ToString('dd/MM/yyyy HH:mm')

function Get-Patterns($el) {
  ($el.GetSupportedPatterns() | ForEach-Object { $_.ProgrammaticName -replace 'PatternIdentifiers\.Pattern', '' }) -join ','
}

function Add-Tree($el, [int]$depth, $lines) {
  $c = $el.Current
  $lines.Add(('{0}{1} name="{2}" class="{3}" aid="{4}" pid={5} hwnd=0x{6:X} patterns=[{7}]' -f `
        ('  ' * $depth), $c.ControlType.ProgrammaticName, $c.Name, $c.ClassName, $c.AutomationId, `
        $c.ProcessId, $c.NativeWindowHandle, (Get-Patterns $el)))
  $child = $Walker.GetFirstChild($el)
  while ($null -ne $child) {
    Add-Tree $child ($depth + 1) $lines
    $child = $Walker.GetNextSibling($child)
  }
}

function Find-ById($el, [string]$aid) {
  $el.FindFirst($Scope::Descendants, (New-Object System.Windows.Automation.PropertyCondition($AE::AutomationIdProperty, $aid)))
}

function Get-TestTile([int[]]$pids) {
  $winCond = New-Object System.Windows.Automation.PropertyCondition($AE::ClassNameProperty, 'OperationStatusWindow')
  $tileCond = New-Object System.Windows.Automation.PropertyCondition($AE::ClassNameProperty, 'OperationTileDialog')
  foreach ($w in $AE::RootElement.FindAll($Scope::Children, $winCond)) {
    if ($pids -notcontains $w.Current.ProcessId) { continue }
    foreach ($tile in $w.FindAll($Scope::Descendants, $tileCond)) {
      $item = Find-ById $tile 'eltItemName'
      $props = Find-ById $tile 'eltItemProps'
      if (-not $item -or -not $props) { continue }
      $date = $props.Current.Name -replace '[^0-9/: ]', '' -replace '^[^0-9]*', ''
      if ($item.Current.Name -eq $name -and $date.Trim() -eq $created) { return @{ window = $w; tile = $tile } }
    }
  }
  $null
}

$lock = Start-Process powershell.exe -ArgumentList '-NoProfile', '-Command', "`$wdiagTestLock=1; Start-Sleep 600" `
  -WorkingDirectory $target -WindowStyle Hidden -PassThru
Start-Sleep -Milliseconds 800

$trigger = $null
if ($Mode -eq 'auto') {
  $cmd = "`$s = New-Object -ComObject Shell.Application; `$s.NameSpace('$dstDir').MoveHere('$target', 0); Start-Sleep 600"
  $t0 = Get-Date
  $trigger = Start-Process powershell.exe -ArgumentList '-NoProfile', '-STA', '-Command', $cmd -WindowStyle Minimized -PassThru
  $pids = @($trigger.Id)
}
else {
  $pids = @(Get-Process explorer | ForEach-Object Id)
  Write-Host "Test lock holder PID $($lock.Id) has CWD = $target"
  Write-Host "In Explorer, drag '$name' into 'dst'. Waiting $TimeoutSec s..."
  explorer.exe $srcDir
  $t0 = Get-Date
}

$found = $null
$deadline = (Get-Date).AddSeconds($TimeoutSec)
while (-not $found -and (Get-Date) -lt $deadline) {
  Start-Sleep -Milliseconds 100
  $found = Get-TestTile $pids
}
$detectMs = [int]((Get-Date) - $t0).TotalMilliseconds

$os = Get-CimInstance Win32_OperatingSystem
$summary = [ordered]@{
  mode = $Mode; os = $os.Caption; build = $os.Version; ui_culture = (Get-UICulture).Name
  target = $target; test_created = $created; lock_pid = $lock.Id; test_tile_found = [bool]$found; detect_ms = $detectMs
}

if ($found) {
  $lines = New-Object System.Collections.Generic.List[string]
  Add-Tree $found.window 0 $lines
  $lines | Set-Content -Path (Join-Path $out 'dialog-tree.txt') -Encoding UTF8
  $text = $lines -join "`n"
  $summary.dialog_pid = $found.window.Current.ProcessId
  $summary.tile_title = $found.tile.Current.Name
  $summary.tiles_in_window = $found.window.FindAll($Scope::Descendants, (New-Object System.Windows.Automation.PropertyCondition($AE::ClassNameProperty, 'OperationTileDialog'))).Count
  $summary.full_path_in_tree = $text.Contains($target)
  $summary.parent_path_in_tree = $text.Contains($srcDir)

  if (-not $NoRetry) {
    Stop-Process -Id $lock.Id -Force
    Start-Sleep -Milliseconds 500
    $again = Get-TestTile $pids
    if (-not $again) { throw 'Test tile vanished before retry; nothing invoked.' }
    (Find-ById $again.tile 'eltInterruptRetryBtn').GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
    $moved = $false
    $limit = (Get-Date).AddSeconds(5)
    while ((Get-Date) -lt $limit -and -not $moved) {
      Start-Sleep -Milliseconds 200
      $moved = (Test-Path (Join-Path $dstDir $name)) -and -not (Test-Path $target)
    }
    $summary.retry_invoked_on_test_tile = $true
    $summary.moved_after_retry = $moved
  }
}

foreach ($p in @($lock, $trigger)) { if ($p -and -not $p.HasExited) { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue } }
foreach ($w in @((New-Object -ComObject Shell.Application).Windows())) {
  try { if ($w.Document.Folder.Self.Path -like "$work*") { $w.Quit() } } catch {}
}
$summary | ConvertTo-Json -Depth 4 | Tee-Object -FilePath (Join-Path $out 'summary.json')
Write-Host "Output: $out"

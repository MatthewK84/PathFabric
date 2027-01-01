<#
.SYNOPSIS
Build PathFabric for a Zybo Z7-20, test it on the board and pack the results.

.DESCRIPTION
From the repository folder, in a Command Prompt:

  powershell -ExecutionPolicy Bypass -File hw\vivado\test.ps1 build
  powershell -ExecutionPolicy Bypass -File hw\vivado\test.ps1 board
  powershell -ExecutionPolicy Bypass -File hw\vivado\test.ps1 cold

build  makes the bitstream. The board is not needed.
board  runs the quick, full, soak and power tests.
cold   repeats the full test. Run it after ten minutes with the board off.

Every step updates pathfabric-results.zip, whether it passes or fails. The
computer's name and your user name are removed from the files inside.
#>
param(
  [Parameter(Mandatory = $true, Position = 0)]
  [ValidateSet('build', 'board', 'cold')]
  [string]$Step,
  [ValidateRange(1, 600)][int]$SoakMinutes = 30,
  [ValidateRange(5, 600)][int]$PowerSeconds = 60,
  # Full path of vivado.bat, if the script cannot find it.
  [string]$Vivado = ''
)

Set-StrictMode -Version 2
$ErrorActionPreference = 'Stop'

$Scripts = $PSScriptRoot
$Root = (Resolve-Path (Join-Path $Scripts '../..')).Path
$Results = Join-Path $Root 'board-results'
$Archive = Join-Path $Root 'pathfabric-results.zip'

# Newest vivado.bat on the path or in the usual folders of each drive.
function Find-Vivado {
  if ($Vivado) {
    if (-not (Test-Path $Vivado)) { throw "No file at $Vivado" }
    return (Resolve-Path $Vivado).Path
  }
  $loaded = Get-Command 'vivado.bat' -ErrorAction SilentlyContinue | Select-Object -First 1
  if ($loaded) { return $loaded.Source }
  $found = @()
  foreach ($drive in Get-PSDrive -PSProvider FileSystem) {
    foreach ($folder in 'Xilinx', 'AMDDesignTools', 'AMD') {
      $base = Join-Path $drive.Root $folder
      foreach ($pattern in 'Vivado/*/bin/vivado.bat', '*/Vivado/bin/vivado.bat') {
        $found += @(Get-ChildItem -Path (Join-Path $base $pattern) -ErrorAction SilentlyContinue)
      }
    }
  }
  if ($found.Count -eq 0) {
    throw 'Vivado was not found. Add -Vivado followed by the full path of vivado.bat.'
  }
  return ($found | Sort-Object FullName | Select-Object -Last 1).FullName
}

function Write-Summary([string]$Line) {
  Add-Content -Path (Join-Path $Results 'summary.txt') -Value $Line -Encoding ASCII
  Write-Host $Line
}

# Run one Vivado script. Record the outcome, and stop on a failure.
function Invoke-Vivado([string]$Name, [string]$Script, [string[]]$Options) {
  $log = Join-Path $Results "$Name.log"
  $arguments = @('-mode', 'batch', '-nojournal', '-log', $log, '-source', (Join-Path $Scripts $Script))
  if ($Options) { $arguments += '-tclargs'; $arguments += $Options }
  Write-Host "`n==== $Name ====" -ForegroundColor Cyan
  $clock = [Diagnostics.Stopwatch]::StartNew()
  & $script:Tool @arguments | Out-Host
  $passed = $LASTEXITCODE -eq 0
  $minutes = '{0:N1}' -f $clock.Elapsed.TotalMinutes
  $word = if ($passed) { 'PASS' } else { 'FAIL' }
  Write-Summary "$word  $Name  $minutes minutes"
  if (-not $passed) { throw "$Name failed. The reason is in $log" }
}

# Keep one of the board script's own files under a name that will not change.
function Save-Output([string]$Name, [string]$NewName) {
  Move-Item -Force (Join-Path $Scripts $Name) (Join-Path $Results $NewName)
}

function Start-Build {
  if (Test-Path $Results) { Remove-Item -Recurse -Force $Results }
  New-Item -ItemType Directory $Results | Out-Null
  Write-Summary "Tool: $script:Tool"
  Write-Summary "Processor: $(Get-Processor)"
  Invoke-Vivado 'build' 'build.tcl' @()
}

function Get-Processor {
  if (-not (Get-Command Get-CimInstance -ErrorAction SilentlyContinue)) { return 'unknown' }
  $chip = Get-CimInstance Win32_Processor | Select-Object -First 1
  return "$($chip.Name.Trim()), $($chip.NumberOfCores) cores, $($chip.NumberOfLogicalProcessors) threads"
}

function Start-BoardTests {
  Invoke-Vivado 'quick' 'run.tcl' @('quick')
  Invoke-Vivado 'full' 'run.tcl' @('full')
  Save-Output 'board_log.txt' 'board_log.txt'
  Invoke-Vivado 'soak' 'run.tcl' @('soak', "$SoakMinutes")
  foreach ($round in 1..3) {
    Invoke-Vivado "power_$round" 'run.tcl' @('power', "$PowerSeconds")
    Save-Output 'power_log.txt' "power_log_$round.txt"
  }
}

function Start-ColdTest {
  Invoke-Vivado 'cold' 'run.tcl' @('full')
  Save-Output 'board_log.txt' 'board_log_cold.txt'
}

# Take names out of every text file, then pack them all.
function Save-Results {
  $out = Join-Path $Scripts 'out'
  foreach ($report in 'utilization.txt', 'timing.txt', 'power.txt') {
    $path = Join-Path $out $report
    if (Test-Path $path) { Copy-Item -Force $path (Join-Path $Results "build_$report") }
  }
  # A failed test leaves its own log behind, which is worth keeping.
  foreach ($partial in 'board_log.txt', 'power_log.txt') {
    $path = Join-Path $Scripts $partial
    if (Test-Path $path) { Move-Item -Force $path (Join-Path $Results "unfinished_$partial") }
  }
  $names = @($env:COMPUTERNAME, $env:USERNAME) | Where-Object { $_ -and $_.Length -gt 2 }
  foreach ($file in Get-ChildItem $Results -File) {
    $text = [IO.File]::ReadAllText($file.FullName)
    foreach ($name in $names) {
      $text = [regex]::Replace($text, [regex]::Escape($name), 'removed', 'IgnoreCase')
    }
    [IO.File]::WriteAllText($file.FullName, $text)
  }
  Compress-Archive -Force -Path (Join-Path $Results '*') -DestinationPath $Archive
  Write-Host "`nResults: $Archive" -ForegroundColor Green
}

$script:Tool = Find-Vivado
$bitstream = Join-Path $Scripts 'out/pathfabric.bit'
if ($Step -ne 'build' -and -not ((Test-Path $bitstream) -and (Test-Path $Results))) {
  throw 'Run the build step first.'
}

Push-Location $Root
try {
  switch ($Step) {
    'build' { Start-Build }
    'board' { Start-BoardTests }
    'cold' { Start-ColdTest }
  }
  Write-Host "`nThe $Step step passed." -ForegroundColor Green
} catch {
  Write-Host "`nSTOPPED: $_" -ForegroundColor Red
  Write-Host 'Attach the results file anyway. It shows what went wrong.'
  $failed = $true
} finally {
  Pop-Location
  if (Test-Path $Results) { Save-Results }
}
if (Test-Path variable:failed) { exit 1 }

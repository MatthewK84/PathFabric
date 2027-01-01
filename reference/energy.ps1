<#
.SYNOPSIS
Measure the energy that a Windows laptop spends on one option price.

.DESCRIPTION
From the repository folder, in a Command Prompt:

  powershell -ExecutionPolicy Bypass -File reference\energy.ps1 check
  powershell -ExecutionPolicy Bypass -File reference\energy.ps1 run

check  builds the engine and tries every reading for a few seconds.
run    takes about 50 minutes on battery. It measures the laptop idle, pricing
       on one thread, and pricing on every thread, three times each.

The battery reports the power of the whole laptop, screen included. Many report
only once a minute or so, which is why each phase is several minutes long, and
why the battery figures from a check mean little. Windows 11
may also report the processor's own power, which is recorded when it does.

Both steps write energy-results.zip. It holds no computer or user name.
#>
param(
  [Parameter(Mandatory = $true, Position = 0)]
  [ValidateSet('check', 'run')]
  [string]$Step,
  # Seconds left out at the start of each phase, while the readings settle.
  [ValidateRange(1, 600)][int]$Settle = 90,
  [ValidateRange(5, 3600)][int]$Measure = 240,
  [ValidateRange(1, 20)][int]$Rounds = 3
)

Set-StrictMode -Version 2
$ErrorActionPreference = 'Stop'

if ($Step -eq 'check') { $Settle = 5; $Measure = 15; $Rounds = 1 }
$Root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$Results = Join-Path $Root 'energy-results'
$Archive = Join-Path $Root 'energy-results.zip'
$Target = Join-Path $Root 'target/energy'
$Threads = [Environment]::ProcessorCount
$Phases = @(
  @{ Name = 'idle'; Threads = 0 },
  @{ Name = 'one thread'; Threads = 1 },
  @{ Name = 'all threads'; Threads = $Threads }
)

function Write-Summary([string]$Line) {
  Add-Content -Path (Join-Path $Results 'summary.txt') -Value $Line -Encoding ASCII
  Write-Host $Line
}

# Mean of the numbers in a list, or nothing if there are none.
function Get-Mean($Values) {
  $numbers = @($Values | Where-Object { $null -ne $_ })
  if ($numbers.Count -eq 0) { return $null }
  return ($numbers | Measure-Object -Average).Average
}

function Format-Number($Value, [string]$Pattern) {
  if ($null -eq $Value) { return 'none' }
  return ([double]$Value).ToString($Pattern, [Globalization.CultureInfo]::InvariantCulture)
}

function Find-Cargo {
  $loaded = Get-Command 'cargo' -ErrorAction SilentlyContinue | Select-Object -First 1
  if ($loaded) { return $loaded.Source }
  $usual = Join-Path ([Environment]::GetFolderPath('UserProfile')) '.cargo/bin/cargo.exe'
  if (Test-Path $usual) { return $usual }
  throw 'Rust was not found. docs/energy-guide.md says how to install it.'
}

# Build for this exact processor, so that the CPU gets a fair chance.
function Build-Engine {
  $env:RUSTFLAGS = '-C target-cpu=native'
  & (Find-Cargo) build --release --locked --package pathfabric --bin benchmark --target-dir $Target |
    Out-Host
  if ($LASTEXITCODE -ne 0) { throw 'The engine did not build. The reason is above.' }
  foreach ($name in 'benchmark.exe', 'benchmark') {
    $path = Join-Path $Target "release/$name"
    if (Test-Path $path) { return $path }
  }
  throw "No benchmark program in $Target"
}

# Discharge rate in watts and energy left in watt hours, over every battery.
function Read-Battery {
  try {
    $packs = @(Get-CimInstance -Namespace 'root/wmi' -ClassName 'BatteryStatus')
  } catch {
    $packs = @()
  }
  if ($packs.Count -eq 0) { return @{ Watts = $null; Left = $null; Mains = $null } }
  $watts = ($packs | ForEach-Object { [double]$_.DischargeRate } | Measure-Object -Sum).Sum / 1000
  $left = ($packs | ForEach-Object { [double]$_.RemainingCapacity } | Measure-Object -Sum).Sum / 1000
  $mains = @($packs | Where-Object { $_.PowerOnline }).Count -gt 0
  # Some batteries report a huge number when they do not know the rate.
  if ($watts -le 0 -or $watts -gt 500) { $watts = $null }
  return @{ Watts = $watts; Left = $left; Mains = $mains }
}

# Every value that Windows gives for its energy meters, as raw text.
function Read-Meters {
  try {
    $samples = @((Get-Counter '\Energy Meter(*)\*' -ErrorAction Stop).CounterSamples)
  } catch {
    return @()
  }
  return @($samples | ForEach-Object {
      $parts = $_.Path.Split('\')
      @{
        Name = ($parts[-2] + '\' + $parts[-1]).ToLowerInvariant()
        Value = [double]$_.CookedValue
        Raw = $_.RawValue
      }
    })
}

# Power of the whole processor package in watts. The counter is in milliwatts.
function Select-PackageWatts($Meters) {
  $found = @($Meters | Where-Object { $_.Name -match 'pkg\)\\power$' })
  if ($found.Count -eq 0) { return $null }
  return ($found | ForEach-Object { $_.Value } | Measure-Object -Sum).Sum / 1000
}

# Take a reading about once a second for a while.
function Read-Phase([string]$Phase, [int]$Round, [int]$Seconds) {
  $clock = [Diagnostics.Stopwatch]::StartNew()
  $readings = @()
  while ($clock.Elapsed.TotalSeconds -lt $Seconds) {
    $started = $clock.Elapsed.TotalSeconds
    $battery = Read-Battery
    $meters = @(Read-Meters)
    $package = Select-PackageWatts $meters
    $readings += @{ At = $started; Watts = $battery.Watts; Left = $battery.Left; Package = $package }
    $common = @($Round, $Phase, (Format-Number $started 'F2'))
    $rows = @(
      ($common + @('battery_watts', (Format-Number $battery.Watts 'F3'), '')) -join ','
      ($common + @('battery_watt_hours', (Format-Number $battery.Left 'F3'), '')) -join ','
    )
    foreach ($meter in $meters) {
      $rows += ($common + @($meter.Name, (Format-Number $meter.Value 'R'), $meter.Raw)) -join ','
    }
    Add-Content -Path (Join-Path $Results 'samples.csv') -Value $rows -Encoding ASCII
    $rest = 1000 * (1 - ($clock.Elapsed.TotalSeconds - $started))
    if ($rest -gt 0) { Start-Sleep -Milliseconds ([int]$rest) }
  }
  return $readings
}

# Watts from the energy that left the battery. The reading moves in steps, so
# this counts from the first step to the last, and not between steps.
function Get-Drain($Readings) {
  $steps = @()
  $before = $Readings[0].Left
  foreach ($reading in $Readings) {
    if ($null -eq $reading.Left) { return $null }
    if ($reading.Left -ne $before) { $steps += $reading }
    $before = $reading.Left
  }
  if ($steps.Count -lt 2) { return $null }
  return 3600 * ($steps[0].Left - $steps[-1].Left) / ($steps[-1].At - $steps[0].At)
}

function Start-Load([string]$Engine, [int]$Count, [string]$Output) {
  $env:RAYON_NUM_THREADS = "$Count"
  # A little longer than the readings, so that the last one is under load.
  $arguments = @('hold', "$Settle", "$($Measure + 3)")
  $load = Start-Process -FilePath $Engine -ArgumentList $arguments -PassThru -NoNewWindow `
    -RedirectStandardOutput $Output
  # Windows PowerShell forgets the exit code unless the handle is read early.
  $null = $load.Handle
  return $load
}

# The engine prints: prices, seconds, price, standard error.
function Read-Load($Load, [string]$Output) {
  $Load.WaitForExit()
  if ($Load.ExitCode -ne 0) { throw "The engine stopped with code $($Load.ExitCode)" }
  $words = (Get-Content $Output | Select-Object -First 1).Split(' ')
  Remove-Item $Output
  return @{ Prices = [double]$words[0]; Seconds = [double]$words[1]; Error = [double]$words[3] }
}

function Measure-Phase([string]$Engine, $Phase, [int]$Round) {
  $output = Join-Path $Results 'load.txt'
  $load = $null
  if ($Phase.Threads -gt 0) { $load = Start-Load $Engine $Phase.Threads $output }
  try {
    Start-Sleep -Seconds $Settle
    $readings = @(Read-Phase $Phase.Name $Round $Measure)
    $done = if ($load) { Read-Load $load $output } else { $null }
  } finally {
    if ($load -and -not $load.HasExited) { $load.Kill() }
  }
  return @{
    Name = $Phase.Name
    Laptop = Get-Mean ($readings | ForEach-Object { $_.Watts })
    Drained = Get-Drain $readings
    Package = Get-Mean ($readings | ForEach-Object { $_.Package })
    Milliseconds = if ($done) { 1000 * $done.Seconds / $done.Prices } else { $null }
    Error = if ($done) { $done.Error } else { $null }
  }
}

function Write-Row($Row, [string]$Label) {
  $cells = @(
    $Label.PadRight(5), $Row.Name.PadRight(12),
    (Format-Number $Row.Laptop 'F2').PadLeft(9), (Format-Number $Row.Drained 'F2').PadLeft(9),
    (Format-Number $Row.Package 'F2').PadLeft(9), (Format-Number $Row.Milliseconds 'F3').PadLeft(9)
  )
  Write-Summary ($cells -join ' ')
}

# Watts times milliseconds gives millijoules.
function Write-Energy($Averages) {
  $idle = $Averages[0]
  Write-Summary ''
  Write-Summary 'Millijoules for one price:'
  foreach ($row in $Averages | Select-Object -Skip 1) {
    foreach ($source in @(@('Laptop', 'whole laptop'), @('Package', 'processor only'))) {
      $watts = $row[$source[0]]
      $rest = $idle[$source[0]]
      if ($null -eq $watts -or $null -eq $rest) { continue }
      $total = Format-Number ($watts * $row.Milliseconds) 'F2'
      $extra = Format-Number (($watts - $rest) * $row.Milliseconds) 'F2'
      Write-Summary "$($row.Name), $($source[1]): $total in total, $extra above idle"
    }
  }
}

function Get-Average($Rows, [string]$Name) {
  $own = @($Rows | Where-Object { $_.Name -eq $Name })
  $average = @{ Name = $Name }
  foreach ($key in 'Laptop', 'Drained', 'Package', 'Milliseconds', 'Error') {
    $average[$key] = Get-Mean ($own | ForEach-Object { $_[$key] })
  }
  return $average
}

function Write-Setup {
  Write-Summary "Step: $Step, $Settle s to settle, $Measure s measured, $Rounds rounds"
  if ($env:OS -eq 'Windows_NT') {
    $chip = Get-CimInstance Win32_Processor | Select-Object -First 1
    Write-Summary "Processor: $($chip.Name.Trim()), $($chip.NumberOfCores) cores, $Threads threads"
    Write-Summary "Computer: $((Get-CimInstance Win32_ComputerSystem).Model)"
    Write-Summary "Windows: $([Environment]::OSVersion.Version)"
  }
}

# Say what works, and stop a real run that could not give an answer.
function Test-Readings {
  $battery = Read-Battery
  $charge = $null
  try {
    $charge = Get-Mean (Get-CimInstance Win32_Battery | ForEach-Object { $_.EstimatedChargeRemaining })
  } catch {
    Write-Host 'The battery level could not be read.'
  }
  $problems = @()
  if ($null -eq $battery.Mains) { $problems += 'Windows gives no battery readings here' }
  elseif ($battery.Mains) { $problems += 'the charger is plugged in' }
  elseif ($null -eq $battery.Watts) { $problems += 'the battery does not say how fast it drains' }
  if ($null -ne $charge -and $charge -lt 60) { $problems += "the battery is at $charge%, and needs 60%" }
  $package = Select-PackageWatts @(Read-Meters)
  Write-Summary "Battery: $(Format-Number $charge 'F0')%, $(Format-Number $battery.Watts 'F2') W"
  Write-Summary "Processor power: $(Format-Number $package 'F2') W"
  if ($problems.Count -eq 0) { return $true }
  Write-Summary "NOT READY: $($problems -join ', and ')."
  return $false
}

# Stop the laptop and its screen from going to sleep while this script runs.
function Set-Awake {
  if ($env:OS -ne 'Windows_NT') { return }
  Add-Type -Namespace PathFabric -Name Sleep -MemberDefinition @'
[DllImport("kernel32.dll")] private static extern uint SetThreadExecutionState(uint flags);
public static void Prevent() { SetThreadExecutionState(0x80000003u); }
public static void Allow() { SetThreadExecutionState(0x80000000u); }
'@
  [PathFabric.Sleep]::Prevent()
}

function Start-Rounds([string]$Engine) {
  $minutes = [Math]::Ceiling($Rounds * $Phases.Count * ($Settle + $Measure + 3) / 60)
  Write-Host "`nThis takes about $minutes minutes. Leave the laptop alone until it ends.`n"
  Write-Summary ''
  Write-Summary 'round phase          laptop W drained W  package W  ms/price'
  $rows = @()
  foreach ($round in 1..$Rounds) {
    foreach ($phase in $Phases) {
      $row = Measure-Phase $Engine $phase $round
      Write-Row $row "$round"
      $rows += $row
    }
  }
  $averages = @($Phases | ForEach-Object { Get-Average $rows $_.Name })
  foreach ($average in $averages) { Write-Row $average 'mean' }
  Write-Summary "Standard error of each price: $(Format-Number $averages[1].Error 'F5')"
  Write-Energy $averages
}

$old = @{ Flags = $env:RUSTFLAGS; Threads = $env:RAYON_NUM_THREADS }
$failed = $false
Push-Location $Root
try {
  if (Test-Path $Results) { Remove-Item -Recurse -Force $Results }
  New-Item -ItemType Directory $Results | Out-Null
  Add-Content -Path (Join-Path $Results 'samples.csv') -Encoding ASCII `
    -Value 'round,phase,seconds,reading,value,raw'
  $engine = Build-Engine
  Write-Setup
  $ready = Test-Readings
  if ($Step -eq 'run' -and -not $ready) { throw 'Fix the problem above, then run this again.' }
  Set-Awake
  Start-Rounds $engine
  if ($ready) { Write-Host "`nThe $Step step passed." -ForegroundColor Green }
  else { Write-Host "`nThe engine works, but the laptop is not ready to measure." -ForegroundColor Yellow }
} catch {
  Write-Host "`nSTOPPED: $_" -ForegroundColor Red
  Add-Content -Path (Join-Path $Results 'summary.txt') -Value "STOPPED: $_" -Encoding ASCII
  $failed = $true
} finally {
  Pop-Location
  $env:RUSTFLAGS = $old.Flags
  $env:RAYON_NUM_THREADS = $old.Threads
  if ($env:OS -eq 'Windows_NT' -and ('PathFabric.Sleep' -as [type])) { [PathFabric.Sleep]::Allow() }
  if (Test-Path $Results) {
    Compress-Archive -Force -Path (Join-Path $Results '*') -DestinationPath $Archive
    Write-Host "Results: $Archive" -ForegroundColor Green
  }
}
if ($failed) { exit 1 }

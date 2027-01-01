# Test the pricer on a Zybo Z7-20. Build it first with build.tcl.
#
# From the repository folder:
#   vivado -mode batch -source hw/vivado/run.tcl -tclargs quick
#   vivado -mode batch -source hw/vivado/run.tcl -tclargs full
#   vivado -mode batch -source hw/vivado/run.tcl -tclargs soak 10
#   vivado -mode batch -source hw/vivado/run.tcl -tclargs power 30
#
# quick  prices one contract.
# full   prices every contract in board_jobs.txt and writes board_log.txt.
# soak   repeats every contract for a number of minutes.
# power  measures the board idle, then busy, for a number of seconds each, and
#        writes power_log.txt.
#
# Every mode compares every sum with the Rust model, and stops at 85 C.

set here [file dirname [file normalize [info script]]]
set hottest 85.0

# ---- Registers over USB ----

proc write_word {address data} {
  create_hw_axi_txn -force send [get_hw_axis hw_axi_1] -type write \
    -address [format %08x $address] -data $data -len 1
  run_hw_axi [get_hw_axi_txns send]
}

proc read_word {address} {
  create_hw_axi_txn -force fetch [get_hw_axis hw_axi_1] -type read \
    -address [format %08x $address] -len 1
  run_hw_axi [get_hw_axi_txns fetch]
  return [string tolower [get_property DATA [get_hw_axi_txns fetch]]]
}

proc wait_until_done {} {
  for {set tries 0} {$tries < 1000} {incr tries} {
    if {[read_word 0x00] eq "00000001"} { return }
    after 10
  }
  error "The board did not finish. Check that the clock is running."
}

# ---- Contracts ----

# Words of one line of board_jobs.txt. Lane -1 is the contract's own line.
proc job_words {job lane} {
  global lines lanes
  return [lindex $lines [expr {2 + $job * ($lanes + 1) + $lane}]]
}

proc load_job {job} {
  global lanes
  foreach address {0x10 0x14 0x18 0x1C 0x20 0x24 0x28 0x2C 0x30} word [job_words $job -1] {
    write_word $address $word
  }
  for {set lane 0} {$lane < $lanes} {incr lane} {
    write_word 0x34 [format %08x $lane]
    foreach address {0x40 0x44 0x48 0x4C} word [lrange [job_words $job $lane] 0 3] {
      write_word $address $word
    }
  }
}

# Compare every lane with the Rust model. Return the log lines and mismatches.
proc collect {job} {
  global lanes
  scan [read_word 0x0C][read_word 0x08] %llx clocks
  set rows {}
  set wrong 0
  for {set lane 0} {$lane < $lanes} {incr lane} {
    write_word 0x34 [format %08x $lane]
    set sums {}
    foreach address {0x54 0x50 0x60 0x5C 0x58} {
      lappend sums [read_word $address]
    }
    lappend rows "$job $lane $clocks [join $sums]"
    set wanted [lrange [job_words $job $lane] 4 8]
    if {$sums ne $wanted} {
      incr wrong
      puts "MISMATCH: contract $job, lane $lane: got $sums, wanted $wanted"
    }
  }
  return [list $rows $wrong]
}

proc run_job {job} {
  load_job $job
  write_word 0x00 00000001
  wait_until_done
  return [collect $job]
}

# ---- Temperature and current, from the chip's own converter ----

# Measure the chip's temperature and the V_P/V_N input, averaging 256 samples.
# On this board, V_P/V_N carries the input current.
proc start_sensors {} {
  set sensor [lindex [get_hw_sysmons] 0]
  foreach {address value} {41 0ffe 40 3000 48 0901 4a 0900 41 2ffe} {
    set_hw_sysmon_reg $sensor $address $value
  }
  after 500
}

proc sensor_code {address} {
  scan [get_hw_sysmon_reg [lindex [get_hw_sysmons] 0] $address] %x code
  # The low four bits of a register are not part of the 12-bit result.
  return [expr {$code >> 4}]
}

proc temperature {} {
  return [expr {[sensor_code 00] * 503.975 / 4096 - 273.15}]
}

# Figure 1.4.1 of Digilent's Zybo Z7 Reference Manual.
proc amps {} {
  return [expr {([sensor_code 03] * 244.0 / 3900 - 0.8) / 52}]
}

proc check_temperature {} {
  global hottest
  set now [temperature]
  if {$now >= $hottest} {
    error [format "Stopped at %.1f C. Switch the board off and add a fan." $now]
  }
  return $now
}

# ---- Modes ----

proc full {jobs} {
  global here lanes
  set log [open $here/board_log.txt w]
  puts $log "# job lane clocks total_high total_low squares_high squares_middle squares_low"
  set mismatches 0
  for {set job 0} {$job < $jobs} {incr job} {
    lassign [run_job $job] rows wrong
    incr mismatches $wrong
    puts $log [join $rows "\n"]
  }
  puts $log "# $jobs contracts on $lanes lanes, $mismatches mismatches"
  close $log
  return $mismatches
}

proc soak {jobs minutes} {
  set stop [expr {[clock seconds] + 60 * $minutes}]
  set mismatches 0
  set rounds 0
  while {[clock seconds] < $stop} {
    for {set job 0} {$job < $jobs} {incr job} {
      incr mismatches [lindex [run_job $job] 1]
    }
    incr rounds
    puts [format "SOAK: round %d, %d mismatches, %.1f C" \
      $rounds $mismatches [check_temperature]]
  }
  return $mismatches
}

# Average current over a number of seconds. A busy board restarts the last
# contract whenever it finishes, and its sums are checked at the end.
proc average_amps {seconds busy} {
  set stop [expr {[clock seconds] + $seconds}]
  set total 0.0
  set samples 0
  while {[clock seconds] < $stop} {
    if {$busy} { write_word 0x00 00000001 }
    # The long contract runs for 400 ms. Read while it is still going.
    after 100
    set total [expr {$total + [amps]}]
    incr samples
    if {$busy} { wait_until_done }
    check_temperature
  }
  return [expr {$total / $samples}]
}

proc power {jobs seconds} {
  global here
  set job [expr {$jobs - 1}]
  load_job $job
  set idle [average_amps $seconds 0]
  set busy [average_amps $seconds 1]
  set mismatches [lindex [collect $job] 1]
  if {$idle < 0.05 || $busy > 4.0} {
    error "The current readings make no sense: idle $idle A, busy $busy A"
  }
  set log [open $here/power_log.txt w]
  foreach {name value} [list idle_amps $idle busy_amps $busy \
      idle_watts [expr {5 * $idle}] busy_watts [expr {5 * $busy}] \
      temperature_c [temperature]] {
    puts $log [format "%s %.4f" $name $value]
    puts [format "POWER: %s %.4f" $name $value]
  }
  puts $log "# Watts assume a 5.0 V supply. They cover the whole board."
  close $log
  return $mismatches
}

# ---- Start ----

set mode full
set amount ""
if {$argc > 0} { set mode [lindex $argv 0] }
if {$argc > 1} { set amount [lindex $argv 1] }
if {$mode ni {quick full soak power}} {
  error "Choose quick, full, soak or power, not $mode"
}

set input [open $here/board_jobs.txt r]
set lines [split [string trim [read $input]] "\n"]
close $input
scan [lindex $lines 0] %x lanes
set jobs [expr {([llength $lines] - 1) / ($lanes + 1)}]

open_hw_manager
connect_hw_server
open_hw_target
set device [lindex [get_hw_devices xc7z020*] 0]
if {$device eq ""} {
  error "No Zybo Z7-20 found. Check the cable, the power switch and the drivers."
}
current_hw_device $device
set_property PROGRAM.FILE $here/out/pathfabric.bit $device
if {[file exists $here/out/pathfabric.ltx]} {
  set_property PROBES.FILE $here/out/pathfabric.ltx $device
}
program_hw_devices $device
refresh_hw_device $device
reset_hw_axi [get_hw_axis hw_axi_1]

if {[read_word 0x3C] ne "50464142"} {
  error "The board does not answer as PathFabric"
}
if {[read_word 0x04] ne [string trim [lindex $lines 0]]} {
  error "board_jobs.txt is for $lanes lanes, but the bitstream has another number"
}
start_sensors
puts [format "START: %d lanes, %.1f C" $lanes [check_temperature]]

switch $mode {
  quick { set mismatches [lindex [run_job 0] 1] }
  full { set mismatches [full $jobs] }
  soak { set mismatches [soak $jobs [expr {$amount eq "" ? 10 : $amount}]] }
  power { set mismatches [power $jobs [expr {$amount eq "" ? 30 : $amount}]] }
}
set final [temperature]
close_hw_manager

if {$mismatches > 0} {
  error "FAIL: $mismatches lanes differ from the Rust model"
}
puts [format "PASS: %s, every sum matches the Rust model, %.1f C" $mode $final]

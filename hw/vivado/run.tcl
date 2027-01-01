# Program a Zybo Z7-20, run every contract in board_jobs.txt and compare the
# sums with the Rust model.
#
# From the repository folder:  vivado -mode batch -source hw/vivado/run.tcl
# Writes hw/vivado/board_log.txt

set here [file dirname [file normalize [info script]]]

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
  error "The board did not finish"
}

# Read one result for a lane: total, then squares, high words first.
proc read_sums {lane} {
  write_word 0x34 [format %08x $lane]
  set sums {}
  foreach address {0x54 0x50 0x60 0x5C 0x58} {
    lappend sums [read_word $address]
  }
  return $sums
}

open_hw_manager
connect_hw_server
open_hw_target
set device [lindex [get_hw_devices xc7z020*] 0]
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

set input [open $here/board_jobs.txt r]
set lines [split [string trim [read $input]] "\n"]
close $input
scan [lindex $lines 0] %x lanes
if {[read_word 0x04] ne [lindex $lines 0]} {
  error "board_jobs.txt is for $lanes lanes, but the bitstream has another number"
}

set log [open $here/board_log.txt w]
puts $log "# job lane clocks total_high total_low squares_high squares_middle squares_low"
set mismatches 0
set jobs [expr {([llength $lines] - 1) / ($lanes + 1)}]
for {set job 0} {$job < $jobs} {incr job} {
  set first [expr {1 + $job * ($lanes + 1)}]
  foreach address {0x10 0x14 0x18 0x1C 0x20 0x24 0x28 0x2C 0x30} word [lindex $lines $first] {
    write_word $address $word
  }
  for {set lane 0} {$lane < $lanes} {incr lane} {
    write_word 0x34 [format %08x $lane]
    set fields [lindex $lines [expr {$first + 1 + $lane}]]
    foreach address {0x40 0x44 0x48 0x4C} word [lrange $fields 0 3] {
      write_word $address $word
    }
  }
  write_word 0x00 00000001
  wait_until_done
  scan [read_word 0x0C][read_word 0x08] %llx clocks
  for {set lane 0} {$lane < $lanes} {incr lane} {
    set sums [read_sums $lane]
    puts $log "$job $lane $clocks [join $sums]"
    set wanted [lrange [lindex $lines [expr {$first + 1 + $lane}]] 4 8]
    if {$sums ne $wanted} {
      incr mismatches
      puts "Contract $job, lane $lane: got $sums, wanted $wanted"
    }
  }
}
puts $log "# $jobs contracts on $lanes lanes, $mismatches mismatches"
close $log
close_hw_manager

if {$mismatches > 0} {
  error "$mismatches results differ from the Rust model"
}
puts "PathFabric: all $jobs contracts match the Rust model on $lanes lanes"

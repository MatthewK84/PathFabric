# Build the bitstream for a Zybo Z7-20.
#
# From the repository folder:  vivado -mode batch -source hw/vivado/build.tcl
# Writes hw/vivado/out/: pathfabric.bit, utilization.txt, timing.txt, power.txt

set here [file dirname [file normalize [info script]]]
set rtl [file normalize $here/../rtl]
set out $here/out
set lanes 8
file mkdir $out
# An old bitstream must not survive a failed build.
file delete -force $out/pathfabric.bit $out/pathfabric.ltx

create_project -in_memory -part xc7z020clg400-1
set_property target_language VHDL [current_project]

foreach name {pathfabric_pkg tables_pkg random normal power lane pricer zybo_top} {
  read_vhdl -vhdl2008 $rtl/$name.vhd
}
read_xdc $here/zybo_z7_20.xdc

# Registers over USB. Protocol 2 is AXI4-Lite.
file delete -force $out/jtag_axi_0
create_ip -name jtag_axi -vendor xilinx.com -library ip -module_name jtag_axi_0 -dir $out
set_property CONFIG.PROTOCOL {2} [get_ips jtag_axi_0]
generate_target all [get_ips jtag_axi_0]
synth_ip [get_ips jtag_axi_0]

synth_design -top zybo_top -part xc7z020clg400-1 -generic LANES=$lanes
opt_design
place_design
phys_opt_design
route_design

report_utilization -hierarchical -file $out/utilization.txt
report_timing_summary -file $out/timing.txt
report_power -file $out/power.txt

set slack [get_property SLACK [get_timing_paths -delay_type max]]
set hold [get_property SLACK [get_timing_paths -delay_type min]]
puts "PathFabric: $lanes lanes, setup slack $slack ns, hold slack $hold ns"
if {$slack < 0 || $hold < 0} {
  error "Timing failed at 125 MHz. See $out/timing.txt"
}
write_bitstream -force $out/pathfabric.bit
write_debug_probes -force $out/pathfabric.ltx
puts "PathFabric: wrote $out/pathfabric.bit"

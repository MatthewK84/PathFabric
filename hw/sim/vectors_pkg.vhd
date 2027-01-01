-- Reading the Rust model's test vectors.

library ieee;
use ieee.std_logic_1164.all;
use std.textio.all;

package vectors_pkg is
  -- Next hexadecimal field of a line.
  procedure take(variable source : inout line; variable field : out std_logic_vector);
end package;

package body vectors_pkg is
  procedure take(variable source : inout line; variable field : out std_logic_vector) is
    variable good : boolean;
  begin
    hread(source, field, good);
    assert good report "unreadable vector" severity failure;
  end procedure;
end package body;

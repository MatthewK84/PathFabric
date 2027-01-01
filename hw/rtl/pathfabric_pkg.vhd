-- Widths and types shared by every block. The same numbers are constants in
-- crates/pathfabric/src/hardware.

library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

package pathfabric_pkg is
  -- Fraction bits at each stage.
  constant NORMAL_BITS      : natural := 14;
  constant PRICE_BITS       : natural := 16;
  constant LOG_BITS         : natural := 26;
  constant SCALE_BITS       : natural := 23;
  constant RECIPROCAL_BITS  : natural := 16;
  constant LOG_SUM_BITS     : natural := 13;
  constant SLOPE_BITS       : natural := 8;
  constant COEFFICIENT_BITS : natural := 24;
  constant OFFSET_BITS      : natural := 17;
  constant MANTISSA_BITS    : natural := 22;
  -- A log position carries every bit of scale times draw.
  constant POSITION_BITS    : natural := SCALE_BITS + NORMAL_BITS;

  subtype normal_t is signed(17 downto 0);
  subtype log_t is signed(31 downto 0);
  subtype price_t is unsigned(22 downto 0);
  subtype seed_t is std_logic_vector(127 downto 0);
  subtype total_t is signed(63 downto 0);
  subtype squares_t is unsigned(95 downto 0);

  -- One contract, as the host writes it.
  type job_t is record
    steps      : unsigned(8 downto 0);
    paths      : unsigned(30 downto 0);
    scale      : signed(24 downto 0);
    drift      : signed(42 downto 0);
    reciprocal : unsigned(16 downto 0);
    strike_sum : unsigned(30 downto 0);
    strike     : unsigned(22 downto 0);
    slope      : unsigned(16 downto 0);
  end record;

  -- Shift right and round to the nearest integer, with halves rounded up.
  function round_shift(value : signed; shift : positive) return signed;
end package;

package body pathfabric_pkg is
  function round_shift(value : signed; shift : positive) return signed is
    variable half : signed(value'length downto 0) := (others => '0');
  begin
    half(shift - 1) := '1';
    return shift_right(resize(value, value'length + 1) + half, shift);
  end function;
end package body;

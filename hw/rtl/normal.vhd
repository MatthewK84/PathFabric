-- Normal draw from 32 random bits, by inverting the normal distribution.
-- A quadratic covers each of 248 segments, which halve in width toward the tail.
-- Latency: 9 clocks. Two multipliers and one 36 Kb memory.

library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use work.pathfabric_pkg.all;
use work.tables_pkg.all;

entity normal is
  port (
    clk    : in  std_logic;
    draw   : in  std_logic_vector(31 downto 0);
    result : out normal_t := (others => '0')
  );
end entity;

architecture rtl of normal is
  subtype tail_t is unsigned(30 downto 0);
  subtype offset_t is signed(OFFSET_BITS downto 0);
  type offsets_t is array (natural range <>) of offset_t;
  subtype row_t is std_logic_vector(71 downto 0);
  type rows_t is array (natural range <>) of row_t;

  -- Zeros before the leading one. The last bit of a tail is always one.
  function zeros(value : tail_t) return natural is
  begin
    for bit_index in tail_t'high downto 1 loop
      if value(bit_index) = '1' then
        return tail_t'high - bit_index;
      end if;
    end loop;
    return tail_t'high;
  end function;

  signal tail     : tail_t                       := (others => '0');
  signal octave   : unsigned(4 downto 0)         := (others => '0');
  signal address  : unsigned(7 downto 0)         := (others => '0');
  signal offset   : offsets_t(2 to 6)            := (others => (others => '0'));
  signal row      : rows_t(3 to 7)               := (others => (others => '0'));
  signal negative : std_logic_vector(1 to 8)     := (others => '0');
  signal bend     : signed(39 downto 0)          := (others => '0');
  signal inner    : signed(23 downto 0)          := (others => '0');
  signal climb    : signed(41 downto 0)          := (others => '0');
  signal size     : signed(28 downto 0)          := (others => '0');

  attribute rom_style        : string;
  attribute rom_style of row : signal is "block";
begin
  process (clk)
    variable value   : tail_t;
    variable rest    : tail_t;
    variable rounded : signed(size'length downto 0);
  begin
    if rising_edge(clk) then
      negative <= draw(31) & negative(1 to 7);

      -- 1. Find the octave.
      value  := unsigned(draw(30 downto 1)) & '1';
      tail   <= value;
      octave <= to_unsigned(zeros(value), 5);

      -- 2. Drop the leading one. The segment follows it, then the offset.
      rest      := shift_left(shift_left(tail, to_integer(octave)), 1);
      address   <= octave & rest(30 downto 28);
      offset(2) <= signed('0' & rest(27 downto 28 - OFFSET_BITS));

      -- 3 and 4. Read the coefficients, with an output register for speed.
      row(3)           <= NORMAL_ROM(to_integer(address));
      row(4 to 7)      <= row(3 to 6);
      offset(3 to 6)   <= offset(2 to 5);

      -- 5 to 8. constant + offset * (slope + offset * curvature)
      bend  <= signed(row(4)(21 downto 0)) * offset(4);
      inner <= resize(signed(row(5)(44 downto 22)), 24)
               + resize(shift_right(bend, OFFSET_BITS), 24);
      climb <= inner * offset(6);
      size  <= signed(resize(unsigned(row(7)(71 downto 45)), 29))
               + resize(shift_right(climb, OFFSET_BITS), 29);

      -- 9. Round and apply the sign.
      rounded := round_shift(size, COEFFICIENT_BITS - NORMAL_BITS);
      if negative(8) = '1' then
        result <= resize(-rounded, 18);
      else
        result <= resize(rounded, 18);
      end if;
    end if;
  end process;
end architecture;

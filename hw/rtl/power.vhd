-- Two to the power of a log with 26 fraction bits.
-- The whole part is a shift. The fraction is a straight line between 512 points.
-- Latency: 6 clocks. One multiplier and one 18 Kb memory.

library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use work.pathfabric_pkg.all;
use work.tables_pkg.all;

entity power is
  port (
    clk    : in  std_logic;
    log    : in  log_t;
    result : out price_t := (others => '0')
  );
end entity;

architecture rtl of power is
  subtype row_t is std_logic_vector(35 downto 0);
  type rows_t is array (natural range <>) of row_t;
  type offsets_t is array (natural range <>) of signed(OFFSET_BITS downto 0);
  type wholes_t is array (natural range <>) of signed(5 downto 0);

  signal row       : rows_t(1 to 3)        := (others => (others => '0'));
  signal offset    : offsets_t(1 to 2)     := (others => (others => '0'));
  signal whole     : wholes_t(1 to 4)      := (others => (others => '0'));
  signal rise      : signed(32 downto 0)   := (others => '0');
  signal mantissa  : unsigned(23 downto 0) := (others => '0');
  signal shifted   : unsigned(24 downto 0) := (others => '0');
  signal saturated : std_logic             := '0';

  attribute rom_style        : string;
  attribute rom_style of row : signal is "block";
begin
  process (clk)
    variable places  : integer range -25 to 38;
    variable rounded : unsigned(24 downto 0);
  begin
    if rising_edge(clk) then
      whole(1)      <= log(31 downto 26);
      whole(2 to 4) <= whole(1 to 3);

      -- 1 and 2. Read the table, with an output register for speed.
      row(1)    <= POWER_ROM(to_integer(unsigned(log(25 downto 17))));
      row(2)    <= row(1);
      row(3)    <= row(2);
      offset(1) <= signed('0' & log(16 downto 0));
      offset(2) <= offset(1);

      -- 3 and 4. Interpolate.
      rise     <= signed('0' & row(2)(13 downto 0)) * offset(2);
      mantissa <= ("01" & unsigned(row(3)(35 downto 14)))
                  + resize(unsigned(round_shift(rise, OFFSET_BITS)), 24);

      -- 5. Shift, keeping one extra bit for rounding.
      places := MANTISSA_BITS - PRICE_BITS - to_integer(whole(4));
      if places < 0 then
        saturated <= '1';
        shifted   <= (others => '0');
      else
        saturated <= '0';
        shifted   <= shift_right(mantissa & '0', places);
      end if;

      -- 6. Round.
      rounded := shift_right(shifted + 1, 1);
      if saturated = '1' then
        result <= (others => '1');
      else
        result <= rounded(result'range);
      end if;
    end if;
  end process;
end architecture;

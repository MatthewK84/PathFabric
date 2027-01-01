-- Combined Tausworthe generator with 128 bits of state (L'Ecuyer, 1999).
-- One 32-bit draw per clock, from shifts and exclusive ors alone.
-- Latency: 1 clock from `enable`.

library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use work.pathfabric_pkg.all;

entity random is
  port (
    clk    : in  std_logic;
    load   : in  std_logic;
    seed   : in  seed_t;
    enable : in  std_logic;
    draw   : out std_logic_vector(31 downto 0) := (others => '0')
  );
end entity;

architecture rtl of random is
  subtype word_t is unsigned(31 downto 0);
  signal state : seed_t := (others => '0');

  function advance(word : word_t; left, right, keep, move : natural) return word_t is
    variable masked : word_t := word;
  begin
    masked(keep - 1 downto 0) := (others => '0');
    return shift_left(masked, move) xor shift_right(shift_left(word, left) xor word, right);
  end function;
begin
  process (clk)
    variable a, b, c, d : word_t;
  begin
    if rising_edge(clk) then
      if load = '1' then
        state <= seed;
      elsif enable = '1' then
        a     := advance(unsigned(state(127 downto 96)), 6, 13, 1, 18);
        b     := advance(unsigned(state(95 downto 64)), 2, 27, 3, 2);
        c     := advance(unsigned(state(63 downto 32)), 13, 21, 4, 7);
        d     := advance(unsigned(state(31 downto 0)), 3, 12, 7, 13);
        state <= std_logic_vector(a & b & c & d);
        draw  <= std_logic_vector(a xor b xor c xor d);
      end if;
    end if;
  end process;
end architecture;

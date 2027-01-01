-- Checks the generator, normal draw and power blocks against the Rust model.

library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.textio.all;
use work.pathfabric_pkg.all;
use work.vectors_pkg.all;

entity tb_units is
  generic (FOLDER : string);
end entity;

architecture test of tb_units is
  constant NORMAL_LATENCY : natural := 9;
  constant POWER_LATENCY  : natural := 6;

  signal clk     : std_logic := '0';
  signal stop    : boolean   := false;
  signal load    : std_logic := '0';
  signal enable  : std_logic := '0';
  signal seed    : seed_t    := (others => '0');
  signal draw    : std_logic_vector(31 downto 0);
  signal uniform : std_logic_vector(31 downto 0) := (others => '0');
  signal shock   : normal_t;
  signal log     : log_t := (others => '0');
  signal price   : price_t;
  signal checked : integer_vector(0 to 2) := (others => 0);
begin
  clk <= not clk after 4 ns when not stop else '0';

  generator : entity work.random port map (clk, load, seed, enable, draw);
  inverse : entity work.normal port map (clk, uniform, shock);
  exponential : entity work.power port map (clk, log, price);

  random_test : process
    file vectors  : text open read_mode is FOLDER & "/random.txt";
    variable row  : line;
    variable word : std_logic_vector(31 downto 0);
    variable state : seed_t;
  begin
    for index in 3 downto 0 loop
      readline(vectors, row);
      take(row, word);
      state(32 * index + 31 downto 32 * index) := word;
    end loop;
    seed <= state;
    load <= '1';
    wait until falling_edge(clk);
    load   <= '0';
    enable <= '1';
    while not endfile(vectors) loop
      wait until falling_edge(clk);
      readline(vectors, row);
      take(row, word);
      assert draw = word report "random: " & to_hstring(draw) & " not " & to_hstring(word)
        severity failure;
      checked(0) <= checked(0) + 1;
    end loop;
    wait;
  end process;

  -- New inputs arrive every clock. Results are compared one latency later.
  normal_test : process
    type wanted_t is array (0 to NORMAL_LATENCY - 1) of signed(19 downto 0);
    file vectors     : text open read_mode is FOLDER & "/normal.txt";
    variable row     : line;
    variable bits    : std_logic_vector(31 downto 0);
    variable want    : std_logic_vector(19 downto 0);
    variable pending : wanted_t;
    variable index   : natural := 0;
  begin
    wait until falling_edge(clk);
    while not endfile(vectors) loop
      readline(vectors, row);
      take(row, bits);
      take(row, want);
      if index >= NORMAL_LATENCY then
        assert resize(shock, 20) = pending(index mod NORMAL_LATENCY)
          report "normal: wrong result for row " & integer'image(index - NORMAL_LATENCY + 1)
          severity failure;
        checked(1) <= checked(1) + 1;
      end if;
      uniform <= bits;
      pending(index mod NORMAL_LATENCY) := signed(want);
      index := index + 1;
      wait until falling_edge(clk);
    end loop;
    wait;
  end process;

  power_test : process
    type wanted_t is array (0 to POWER_LATENCY - 1) of unsigned(23 downto 0);
    file vectors     : text open read_mode is FOLDER & "/power.txt";
    variable row     : line;
    variable bits    : std_logic_vector(31 downto 0);
    variable want    : std_logic_vector(23 downto 0);
    variable pending : wanted_t;
    variable index   : natural := 0;
  begin
    wait until falling_edge(clk);
    while not endfile(vectors) loop
      readline(vectors, row);
      take(row, bits);
      take(row, want);
      if index >= POWER_LATENCY then
        assert resize(price, 24) = pending(index mod POWER_LATENCY)
          report "power: wrong result for row " & integer'image(index - POWER_LATENCY + 1)
          severity failure;
        checked(2) <= checked(2) + 1;
      end if;
      log <= signed(bits);
      pending(index mod POWER_LATENCY) := unsigned(want);
      index := index + 1;
      wait until falling_edge(clk);
    end loop;
    wait;
  end process;

  finish : process
  begin
    for clock in 1 to 9_000 loop
      wait until rising_edge(clk);
    end loop;
    assert checked(0) > 3_900 and checked(1) > 3_900 and checked(2) > 3_900
      report "too few vectors checked" severity failure;
    report "units: " & integer'image(checked(0) + checked(1) + checked(2)) & " results match";
    stop <= true;
    wait;
  end process;
end architecture;

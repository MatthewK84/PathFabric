-- Prices whole contracts on one lane and compares the sums with the Rust model.

library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.textio.all;
use work.pathfabric_pkg.all;
use work.vectors_pkg.all;

entity tb_lane is
  generic (FOLDER : string);
end entity;

architecture test of tb_lane is
  signal clk     : std_logic := '0';
  signal stop    : boolean   := false;
  signal start   : std_logic := '0';
  signal seed    : seed_t    := (others => '0');
  signal job     : job_t     := (drift => (others => '0'), scale => (others => '0'),
                                 others => (others => '0'));
  signal done    : std_logic;
  signal total   : total_t;
  signal squares : squares_t;
begin
  clk <= not clk after 4 ns when not stop else '0';

  device : entity work.lane port map (clk, start, seed, job, done, total, squares);

  check : process
    file vectors      : text open read_mode is FOLDER & "/jobs.txt";
    variable row      : line;
    variable short    : std_logic_vector(15 downto 0);
    variable word     : std_logic_vector(31 downto 0);
    variable long     : std_logic_vector(47 downto 0);
    variable next_job : job_t;
    variable want     : std_logic_vector(63 downto 0);
    variable want_sq  : std_logic_vector(95 downto 0);
    variable state    : seed_t;
    variable clocks   : natural;
    variable jobs     : natural := 0;
  begin
    while not endfile(vectors) loop
      readline(vectors, row);
      take(row, short);
      next_job.steps := unsigned(short(8 downto 0));
      take(row, word);
      next_job.paths := unsigned(word(30 downto 0));
      take(row, word);
      next_job.scale := signed(word(24 downto 0));
      take(row, long);
      next_job.drift := signed(long(42 downto 0));
      take(row, word);
      next_job.reciprocal := unsigned(word(16 downto 0));
      take(row, word);
      next_job.strike_sum := unsigned(word(30 downto 0));
      take(row, word);
      next_job.strike := unsigned(word(22 downto 0));
      take(row, word);
      next_job.slope := unsigned(word(16 downto 0));
      for index in 3 downto 0 loop
        take(row, word);
        state(32 * index + 31 downto 32 * index) := word;
      end loop;
      take(row, want);
      take(row, want_sq);

      wait until falling_edge(clk);
      job   <= next_job;
      seed  <= state;
      start <= '1';
      wait until falling_edge(clk);
      start  <= '0';
      clocks := 0;
      loop
        wait until falling_edge(clk);
        clocks := clocks + 1;
        exit when done = '1';
        assert clocks < 1_000_000 report "lane never finished" severity failure;
      end loop;
      assert std_logic_vector(total) = want
        report "total " & to_hstring(total) & " not " & to_hstring(want) severity failure;
      assert std_logic_vector(squares) = want_sq
        report "squares " & to_hstring(squares) & " not " & to_hstring(want_sq) severity failure;
      assert clocks = to_integer(next_job.steps) * to_integer(next_job.paths) + 30 - 1
        report "took " & integer'image(clocks) & " clocks" severity failure;
      jobs := jobs + 1;
    end loop;
    report "lane: " & integer'image(jobs) & " contracts match";
    stop <= true;
    wait;
  end process;
end architecture;

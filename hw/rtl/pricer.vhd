-- Several lanes behind one AXI4-Lite register file.
--
-- Byte address, direction, contents:
--   00 W  start when bit 0 is set        00 R  done in bit 0
--   04 R  number of lanes                3C R  identity, "PFAB"
--   08 R  clocks, low word               0C R  clocks, high word
--   10 W  steps                          14 W  paths per lane
--   18 W  scale                          1C W  drift, low word
--   20 W  drift, high word               24 W  reciprocal
--   28 W  strike times steps             2C W  strike
--   30 W  slope                          34 W  lane that the rest refer to
--   40 to 4C W  seed, four words
--   50 to 54 R  total, low word first    58 to 60 R  squares, low word first
--
-- Registers must not change while a run is active.

library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use work.pathfabric_pkg.all;

entity pricer is
  generic (LANES : positive range 1 to 64 := 8);
  port (
    clk           : in  std_logic;
    resetn        : in  std_logic;
    s_axi_awaddr  : in  std_logic_vector(7 downto 0);
    s_axi_awvalid : in  std_logic;
    s_axi_awready : out std_logic;
    s_axi_wdata   : in  std_logic_vector(31 downto 0);
    s_axi_wvalid  : in  std_logic;
    s_axi_wready  : out std_logic;
    s_axi_bresp   : out std_logic_vector(1 downto 0);
    s_axi_bvalid  : out std_logic := '0';
    s_axi_bready  : in  std_logic;
    s_axi_araddr  : in  std_logic_vector(7 downto 0);
    s_axi_arvalid : in  std_logic;
    s_axi_arready : out std_logic;
    s_axi_rdata   : out std_logic_vector(31 downto 0) := (others => '0');
    s_axi_rresp   : out std_logic_vector(1 downto 0);
    s_axi_rvalid  : out std_logic := '0';
    s_axi_rready  : in  std_logic;
    busy          : out std_logic;
    done          : out std_logic
  );
end entity;

architecture rtl of pricer is
  constant IDENTITY : std_logic_vector(31 downto 0) := x"50464142";

  type seeds_t is array (0 to LANES - 1) of seed_t;
  type totals_t is array (0 to LANES - 1) of total_t;
  type all_squares_t is array (0 to LANES - 1) of squares_t;

  signal job     : job_t := (drift => (others => '0'), scale => (others => '0'),
                             others => (others => '0'));
  signal seeds   : seeds_t := (others => (others => '0'));
  signal chosen  : natural range 0 to LANES - 1 := 0;
  signal start   : std_logic := '0';
  signal running : std_logic := '0';
  signal clocks  : unsigned(63 downto 0) := (others => '0');

  signal lane_done   : std_logic_vector(LANES - 1 downto 0);
  signal all_done    : std_logic := '0';
  signal totals      : totals_t;
  signal all_squares : all_squares_t;
  signal total       : std_logic_vector(63 downto 0) := (others => '0');
  signal squares     : std_logic_vector(95 downto 0) := (others => '0');

  signal write_now : std_logic;
  signal read_now  : std_logic;
begin
  -- Take an address and its data together, one transfer at a time.
  write_now     <= s_axi_awvalid and s_axi_wvalid and not s_axi_bvalid;
  read_now      <= s_axi_arvalid and not s_axi_rvalid;
  s_axi_awready <= write_now;
  s_axi_wready  <= write_now;
  s_axi_arready <= read_now;
  s_axi_bresp   <= "00";
  s_axi_rresp   <= "00";

  write_registers : process (clk)
    variable word : unsigned(31 downto 0);
  begin
    if rising_edge(clk) then
      start <= '0';
      if s_axi_bready = '1' then
        s_axi_bvalid <= '0';
      end if;
      if write_now = '1' then
        s_axi_bvalid <= '1';
        word := unsigned(s_axi_wdata);
        case s_axi_awaddr is
          when x"00" => start <= word(0);
          when x"10" => job.steps <= word(8 downto 0);
          when x"14" => job.paths <= word(30 downto 0);
          when x"18" => job.scale <= signed(word(24 downto 0));
          when x"1C" => job.drift(31 downto 0) <= signed(word);
          when x"20" => job.drift(42 downto 32) <= signed(word(10 downto 0));
          when x"24" => job.reciprocal <= word(16 downto 0);
          when x"28" => job.strike_sum <= word(30 downto 0);
          when x"2C" => job.strike <= word(22 downto 0);
          when x"30" => job.slope <= word(16 downto 0);
          when x"34" =>
            if word < LANES then
              chosen <= to_integer(word(6 downto 0));
            end if;
          when x"40" => seeds(chosen)(127 downto 96) <= s_axi_wdata;
          when x"44" => seeds(chosen)(95 downto 64) <= s_axi_wdata;
          when x"48" => seeds(chosen)(63 downto 32) <= s_axi_wdata;
          when x"4C" => seeds(chosen)(31 downto 0) <= s_axi_wdata;
          when others => null;
        end case;
      end if;
      if resetn = '0' then
        s_axi_bvalid <= '0';
        start        <= '0';
      end if;
    end if;
  end process;

  read_registers : process (clk)
  begin
    if rising_edge(clk) then
      total   <= std_logic_vector(totals(chosen));
      squares <= std_logic_vector(all_squares(chosen));
      if s_axi_rready = '1' then
        s_axi_rvalid <= '0';
      end if;
      if read_now = '1' then
        s_axi_rvalid <= '1';
        s_axi_rdata  <= (others => '0');
        case s_axi_araddr is
          when x"00" => s_axi_rdata(0) <= all_done;
          when x"04" => s_axi_rdata <= std_logic_vector(to_unsigned(LANES, 32));
          when x"08" => s_axi_rdata <= std_logic_vector(clocks(31 downto 0));
          when x"0C" => s_axi_rdata <= std_logic_vector(clocks(63 downto 32));
          when x"3C" => s_axi_rdata <= IDENTITY;
          when x"50" => s_axi_rdata <= total(31 downto 0);
          when x"54" => s_axi_rdata <= total(63 downto 32);
          when x"58" => s_axi_rdata <= squares(31 downto 0);
          when x"5C" => s_axi_rdata <= squares(63 downto 32);
          when x"60" => s_axi_rdata <= squares(95 downto 64);
          when others => null;
        end case;
      end if;
      if resetn = '0' then
        s_axi_rvalid <= '0';
      end if;
    end if;
  end process;

  -- Count clocks from the start of a run until the last lane finishes.
  timing : process (clk)
  begin
    if rising_edge(clk) then
      if start = '1' then
        running  <= '1';
        all_done <= '0';
        clocks   <= (others => '0');
      elsif running = '1' then
        clocks <= clocks + 1;
        if (and lane_done) = '1' then
          running  <= '0';
          all_done <= '1';
        end if;
      end if;
      if resetn = '0' then
        running  <= '0';
        all_done <= '0';
      end if;
    end if;
  end process;

  pipelines : for index in 0 to LANES - 1 generate
    pipeline : entity work.lane
      port map (
        clk     => clk,
        start   => start,
        seed    => seeds(index),
        job     => job,
        done    => lane_done(index),
        total   => totals(index),
        squares => all_squares(index)
      );
  end generate;

  busy <= running;
  done <= all_done;
end architecture;

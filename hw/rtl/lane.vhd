-- One complete pricing pipeline. It accepts one time step per clock and never
-- stalls, so a run takes steps * paths clocks plus a fixed delay.
--
-- Each signal's array index, or the comment beside it, is its age in clocks
-- since the generator was enabled. docs/hardware.md draws the schedule.

library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use work.pathfabric_pkg.all;

entity lane is
  port (
    clk     : in  std_logic;
    start   : in  std_logic;
    seed    : in  seed_t;
    job     : in  job_t;
    done    : out std_logic := '0';
    total   : out total_t   := (others => '0');
    squares : out squares_t := (others => '0')
  );
end entity;

architecture rtl of lane is
  constant LAST_STAGE : natural := 29;
  subtype value_t is signed(33 downto 0);
  type values_t is array (natural range <>) of value_t;
  type payoffs_t is array (natural range <>) of unsigned(30 downto 0);

  -- Control
  signal running : std_logic             := '0';
  signal step    : unsigned(8 downto 0)  := (others => '0');
  signal path    : unsigned(30 downto 0) := (others => '0');
  signal active  : std_logic_vector(1 to LAST_STAGE) := (others => '0');
  signal first   : std_logic_vector(1 to LAST_STAGE) := (others => '0');
  signal last    : std_logic_vector(1 to LAST_STAGE) := (others => '0');
  signal tallied : unsigned(30 downto 0) := (others => '0');

  -- Path
  signal draw      : std_logic_vector(31 downto 0);       -- 1
  signal shock     : normal_t;                            -- 10
  signal product   : signed(42 downto 0) := (others => '0'); -- 11
  signal increment : signed(42 downto 0) := (others => '0'); -- 12
  signal position  : signed(42 downto 0) := (others => '0'); -- 13
  signal log       : log_t               := (others => '0'); -- 14
  signal log_sum   : signed(50 downto 0) := (others => '0'); -- 14

  -- Control variate
  signal log_kept   : signed(24 downto 0)  := (others => '0'); -- 15
  signal average    : signed(42 downto 0)  := (others => '0'); -- 16
  signal geometric  : price_t;                                 -- 22
  signal control    : signed(23 downto 0)  := (others => '0'); -- 23
  signal correction : signed(41 downto 0)  := (others => '0'); -- 24
  signal corrected  : value_t              := (others => '0'); -- 25

  -- Payoff
  signal price     : price_t;                                  -- 20
  signal price_sum : unsigned(30 downto 0) := (others => '0'); -- 21
  signal payoff    : payoffs_t(22 to 25)   := (others => (others => '0'));

  -- Statistics
  signal value     : values_t(26 to 29)    := (others => (others => '0'));
  type products_t is array (natural range <>) of signed(67 downto 0);
  signal square    : products_t(27 to 29)  := (others => (others => '0'));
begin
  -- Hand out steps, and mark the first and last of each path.
  schedule : process (clk)
  begin
    if rising_edge(clk) then
      active <= running & active(1 to LAST_STAGE - 1);
      first  <= '0' & first(1 to LAST_STAGE - 1);
      last   <= '0' & last(1 to LAST_STAGE - 1);
      if step = 0 then
        first(1) <= running;
      end if;
      if step = job.steps - 1 then
        last(1) <= running;
      end if;

      if start = '1' then
        running <= '1';
        step    <= (others => '0');
        path    <= (others => '0');
        active  <= (others => '0');
        last    <= (others => '0');
      elsif running = '1' then
        if step = job.steps - 1 then
          step <= (others => '0');
          path <= path + 1;
          if path = job.paths - 1 then
            running <= '0';
          end if;
        else
          step <= step + 1;
        end if;
      end if;
    end if;
  end process;

  generator : entity work.random
    port map (clk => clk, load => start, seed => seed, enable => running, draw => draw);

  inverse : entity work.normal
    port map (clk => clk, draw => draw, result => shock);

  -- Grow the log price, and sum it over the path.
  walk : process (clk)
  begin
    if rising_edge(clk) then
      product   <= job.scale * shock;
      increment <= product + job.drift;
      if first(12) = '1' then
        position <= increment;
      else
        position <= position + increment;
      end if;
      log <= resize(round_shift(position, POSITION_BITS - LOG_BITS), 32);
      if first(13) = '1' then
        log_sum <= resize(position, 51);
      else
        log_sum <= log_sum + position;
      end if;
    end if;
  end process;

  step_price : entity work.power
    port map (clk => clk, log => log, result => price);

  -- Arithmetic average, less the strike. Both sides are times the steps.
  arithmetic : process (clk)
  begin
    if rising_edge(clk) then
      if first(20) = '1' then
        price_sum <= resize(price, 31);
      else
        price_sum <= price_sum + price;
      end if;
      payoff(22) <= (others => '0');
      if price_sum > job.strike_sum then
        payoff(22) <= price_sum - job.strike_sum;
      end if;
      payoff(23 to 25) <= payoff(22 to 24);
    end if;
  end process;

  average_price : entity work.power
    port map (
      clk    => clk,
      log    => resize(average(42 downto LOG_SUM_BITS + RECIPROCAL_BITS - LOG_BITS), 32),
      result => geometric
    );

  -- Geometric average, less the strike, times the slope.
  covariate : process (clk)
  begin
    if rising_edge(clk) then
      log_kept <= resize(round_shift(log_sum, POSITION_BITS - LOG_SUM_BITS), 25);
      average  <= log_kept * signed('0' & job.reciprocal);
      control  <= (others => '0');
      if geometric > job.strike then
        control <= signed('0' & (geometric - job.strike));
      end if;
      correction <= control * signed('0' & job.slope);
      corrected  <= resize(round_shift(correction, SLOPE_BITS), value_t'length);
    end if;
  end process;

  -- Add each finished path. The square gets spare registers, which the tools
  -- move inside its multipliers.
  statistics : process (clk)
  begin
    if rising_edge(clk) then
      value(26)        <= signed(resize(payoff(25), value_t'length)) - corrected;
      value(27 to 29)  <= value(26 to 28);
      square(27)       <= value(26) * value(26);
      square(28 to 29) <= square(27 to 28);
      if start = '1' then
        total   <= (others => '0');
        squares <= (others => '0');
        tallied <= (others => '0');
        done    <= '0';
      elsif active(29) = '1' and last(29) = '1' then
        total   <= total + value(29);
        squares <= squares + unsigned(square(29));
        tallied <= tallied + 1;
        if tallied = job.paths - 1 then
          done <= '1';
        end if;
      end if;
    end if;
  end process;
end architecture;

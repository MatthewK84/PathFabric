-- Drives the register interface the way the laptop does, with the same file
-- format as the board run, and compares every lane with the Rust model.

library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.textio.all;
use work.pathfabric_pkg.all;
use work.vectors_pkg.all;

entity tb_pricer is
  generic (FOLDER : string);
end entity;

architecture test of tb_pricer is
  constant LANES : positive := 3;
  subtype word_t is std_logic_vector(31 downto 0);
  type words_t is array (natural range <>) of word_t;
  type addresses_t is array (natural range <>) of std_logic_vector(7 downto 0);
  constant JOB_ADDRESSES : addresses_t(0 to 8) :=
    (x"10", x"14", x"18", x"1C", x"20", x"24", x"28", x"2C", x"30");
  constant SEED_ADDRESSES : addresses_t(0 to 3) := (x"40", x"44", x"48", x"4C");
  constant SUM_ADDRESSES  : addresses_t(0 to 4) := (x"54", x"50", x"60", x"5C", x"58");

  signal clk     : std_logic := '0';
  signal resetn  : std_logic := '0';
  signal stop    : boolean   := false;
  signal awaddr, araddr                                   : std_logic_vector(7 downto 0) := x"00";
  signal wdata                                            : word_t    := (others => '0');
  signal rdata                                            : word_t;
  signal awvalid, wvalid, bready, arvalid, rready         : std_logic := '0';
  signal awready, wready, bvalid, arready, rvalid         : std_logic;
  signal bresp, rresp                                     : std_logic_vector(1 downto 0);
  signal busy, done                                       : std_logic;
begin
  clk    <= not clk after 4 ns when not stop else '0';
  resetn <= '1' after 50 ns;

  device : entity work.pricer
    generic map (LANES => LANES)
    port map (
      clk, resetn, awaddr, awvalid, awready, wdata, wvalid, wready, bresp, bvalid, bready,
      araddr, arvalid, arready, rdata, rresp, rvalid, rready, busy, done
    );

  check : process
    procedure write(address : std_logic_vector(7 downto 0); data : word_t) is
    begin
      -- The address arrives one clock before its data, which the bus allows.
      wait until falling_edge(clk);
      awaddr  <= address;
      awvalid <= '1';
      wait until falling_edge(clk);
      assert awready = '0' report "took an address without data" severity failure;
      wdata  <= data;
      wvalid <= '1';
      wait until rising_edge(clk) and awready = '1' and wready = '1';
      wait until falling_edge(clk);
      awvalid <= '0';
      wvalid  <= '0';
      bready  <= '1';
      if bvalid = '0' then
        wait until rising_edge(clk) and bvalid = '1';
      end if;
      wait until falling_edge(clk);
      bready <= '0';
    end procedure;

    procedure read(address : std_logic_vector(7 downto 0); data : out word_t) is
    begin
      wait until falling_edge(clk);
      araddr  <= address;
      arvalid <= '1';
      wait until rising_edge(clk) and arready = '1';
      wait until falling_edge(clk);
      arvalid <= '0';
      -- A slow reader must still find the data waiting.
      wait until falling_edge(clk);
      assert rvalid = '1' report "no data" severity failure;
      data   := rdata;
      rready <= '1';
      wait until falling_edge(clk);
      rready <= '0';
    end procedure;

    file vectors   : text open read_mode is FOLDER & "/board.txt";
    variable row   : line;
    variable word  : word_t;
    variable want  : words_t(0 to 4);
    variable lanes_wanted : words_t(0 to 5 * LANES - 1);
    variable jobs  : natural := 0;
    variable clocks, steps, paths : natural;
  begin
    wait until resetn = '1';
    read(x"3C", word);
    assert word = x"50464142" report "wrong identity" severity failure;
    readline(vectors, row);
    take(row, want(0));
    read(x"04", word);
    assert word = want(0) report "wrong number of lanes" severity failure;

    while not endfile(vectors) loop
      readline(vectors, row);
      for field in JOB_ADDRESSES'range loop
        take(row, word);
        write(JOB_ADDRESSES(field), word);
        if field = 0 then
          steps := to_integer(unsigned(word));
        elsif field = 1 then
          paths := to_integer(unsigned(word));
        end if;
      end loop;
      for lane in 0 to LANES - 1 loop
        write(x"34", std_logic_vector(to_unsigned(lane, 32)));
        readline(vectors, row);
        for field in SEED_ADDRESSES'range loop
          take(row, word);
          write(SEED_ADDRESSES(field), word);
        end loop;
        for field in want'range loop
          take(row, lanes_wanted(5 * lane + field));
        end loop;
      end loop;

      write(x"00", x"00000001");
      loop
        read(x"00", word);
        exit when word(0) = '1';
      end loop;
      for lane in 0 to LANES - 1 loop
        write(x"34", std_logic_vector(to_unsigned(lane, 32)));
        for field in want'range loop
          read(SUM_ADDRESSES(field), word);
          assert word = lanes_wanted(5 * lane + field)
            report "lane " & integer'image(lane) & ": " & to_hstring(word) & " not "
                   & to_hstring(lanes_wanted(5 * lane + field)) severity failure;
        end loop;
      end loop;
      read(x"08", word);
      clocks := to_integer(unsigned(word));
      assert clocks = steps * paths + 30
        report "took " & integer'image(clocks) & " clocks" severity failure;
      jobs := jobs + 1;
    end loop;
    assert jobs > 0 report "no contracts" severity failure;
    report "pricer: " & integer'image(jobs) & " contracts match on "
           & integer'image(LANES) & " lanes";
    stop <= true;
    wait;
  end process;
end architecture;

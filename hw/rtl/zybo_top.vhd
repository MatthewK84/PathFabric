-- The pricer on a Zybo Z7-20. The laptop reaches its registers over USB,
-- through AMD's JTAG to AXI core. The ARM processor is not used.

library ieee;
use ieee.std_logic_1164.all;

entity zybo_top is
  generic (LANES : positive := 8);
  port (
    sysclk : in  std_logic;
    led    : out std_logic_vector(1 downto 0)
  );
end entity;

architecture rtl of zybo_top is
  component jtag_axi_0 is
    port (
      aclk          : in  std_logic;
      aresetn       : in  std_logic;
      m_axi_awaddr  : out std_logic_vector(31 downto 0);
      m_axi_awprot  : out std_logic_vector(2 downto 0);
      m_axi_awvalid : out std_logic;
      m_axi_awready : in  std_logic;
      m_axi_wdata   : out std_logic_vector(31 downto 0);
      m_axi_wstrb   : out std_logic_vector(3 downto 0);
      m_axi_wvalid  : out std_logic;
      m_axi_wready  : in  std_logic;
      m_axi_bresp   : in  std_logic_vector(1 downto 0);
      m_axi_bvalid  : in  std_logic;
      m_axi_bready  : out std_logic;
      m_axi_araddr  : out std_logic_vector(31 downto 0);
      m_axi_arprot  : out std_logic_vector(2 downto 0);
      m_axi_arvalid : out std_logic;
      m_axi_arready : in  std_logic;
      m_axi_rdata   : in  std_logic_vector(31 downto 0);
      m_axi_rresp   : in  std_logic_vector(1 downto 0);
      m_axi_rvalid  : in  std_logic;
      m_axi_rready  : out std_logic
    );
  end component;

  signal settled : std_logic_vector(15 downto 0) := (others => '0');
  signal awaddr, araddr, wdata, rdata                     : std_logic_vector(31 downto 0);
  signal awvalid, awready, wvalid, wready, bvalid, bready : std_logic;
  signal arvalid, arready, rvalid, rready                 : std_logic;
  signal bresp, rresp                                     : std_logic_vector(1 downto 0);
begin
  -- Hold reset for the first 16 clocks.
  process (sysclk)
  begin
    if rising_edge(sysclk) then
      settled <= settled(14 downto 0) & '1';
    end if;
  end process;

  host : component jtag_axi_0
    port map (
      aclk          => sysclk,
      aresetn       => settled(15),
      m_axi_awaddr  => awaddr,
      m_axi_awprot  => open,
      m_axi_awvalid => awvalid,
      m_axi_awready => awready,
      m_axi_wdata   => wdata,
      m_axi_wstrb   => open,
      m_axi_wvalid  => wvalid,
      m_axi_wready  => wready,
      m_axi_bresp   => bresp,
      m_axi_bvalid  => bvalid,
      m_axi_bready  => bready,
      m_axi_araddr  => araddr,
      m_axi_arprot  => open,
      m_axi_arvalid => arvalid,
      m_axi_arready => arready,
      m_axi_rdata   => rdata,
      m_axi_rresp   => rresp,
      m_axi_rvalid  => rvalid,
      m_axi_rready  => rready
    );

  device : entity work.pricer
    generic map (LANES => LANES)
    port map (
      clk           => sysclk,
      resetn        => settled(15),
      s_axi_awaddr  => awaddr(7 downto 0),
      s_axi_awvalid => awvalid,
      s_axi_awready => awready,
      s_axi_wdata   => wdata,
      s_axi_wvalid  => wvalid,
      s_axi_wready  => wready,
      s_axi_bresp   => bresp,
      s_axi_bvalid  => bvalid,
      s_axi_bready  => bready,
      s_axi_araddr  => araddr(7 downto 0),
      s_axi_arvalid => arvalid,
      s_axi_arready => arready,
      s_axi_rdata   => rdata,
      s_axi_rresp   => rresp,
      s_axi_rvalid  => rvalid,
      s_axi_rready  => rready,
      busy          => led(1),
      done          => led(0)
    );
end architecture;

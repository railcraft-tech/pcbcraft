# Models of common chips

**Read this when** a part of the test is a logic chip, a transistor switch, a reset chip, or an I2C memory. [SKILL.md](SKILL.md) says how to run a test.

Copy the blocks that you need into one file, for example `models.vhd`, and name the parts: `"part": ["U3=ls138", "U4=ls245"]`. pcbcraft writes each `entity` from the symbol, so a block here is only the `architecture`. A port is called `p` and the number of the pin.

- **Must: compare the pins with the datasheet of the part on the board.** The numbers here are those of the usual 14, 16, and 20 pin packages. A small package with a pad grid has others.
- The name before `is` has to be the one that you pass in `part`. Rename it as you like. Two parts of one type share a model.
- The letters of the family do not matter here: `ls245` fits HC, LVC, and AHCT. What they change is in "What it does not say" of [SKILL.md](SKILL.md).
- The delays are of the right order, not those of your chip. Long ones, such as the 200 ms of a reset chip, are 200 ns here, so that a test stays short.
- A pin that the symbol calls an input can only be read. When GHDL says that a port cannot be written, the symbol has the wrong type for the pin, or the model has the wrong number.

| Model | Chips | Page |
|---|---|---|
| `ls125` | '125, '126, one-gate buffers | [Buffers](#buffers) |
| `ls244`, `ls541` | '244, '240, '541, '540 | [Buffers](#buffers) |
| `ls245` | '245 and other transceivers with one enable and one direction | [Bus transceiver](#bus-transceiver) |
| `ls04`, `ls07`, `ls08` | '04, '14, '06, '07, '00, '08, '32, '86 | [Gates](#gates) |
| `ls138`, `ls688` | '138, '238, '688, '521 | [Decoder and comparator](#decoder-and-comparator) |
| `ls373`, `ls573`, `ls574` | '373, '573, '374, '574 | [Latches and registers](#latches-and-registers) |
| `ls74` | '74 | [Latches and registers](#latches-and-registers) |
| `ls595`, `ls165` | '595, '165 | [Shift registers](#shift-registers) |
| `nfet` | N-MOSFET as a switch or as a level shifter | [Transistors](#transistors) |
| `ldo`, `supervisor` | Regulator with enable and power good, reset chip | [Supplies and reset](#supplies-and-reset) |
| `ee24` | I2C memory with address pins | [I2C](#i2c) |

## Buffers

'125: four gates, each with its own enable, low = on. For a '126 exchange `'0'` and `'1'` in `gate`. A one-gate '125 in a 5 pin package has the enable on 1, the input on 2, and the output on 4.

```vhdl
architecture model of ls125 is
  function gate(n_oe, a: std_logic) return std_logic is
  begin
    case to_x01(n_oe) is
      when '0' => return to_x01(a);
      when '1' => return 'Z';
      when others => return 'X';
    end case;
  end;
begin
  p3  <= gate(p1, p2)   after 10 ns;
  p6  <= gate(p4, p5)   after 10 ns;
  p8  <= gate(p10, p9)  after 10 ns;
  p11 <= gate(p13, p12) after 10 ns;
end;
```

'244: two groups of four, enables 1 and 19, low = on. The outputs stand in a zigzag, which is a usual place for swapped lines. '240 is the same and inverts.

```vhdl
architecture model of ls244 is
  signal a, b, qa, qb: std_logic_vector(0 to 3);
begin
  a <= to_x01(p2 & p4 & p6 & p8);
  b <= to_x01(p11 & p13 & p15 & p17);
  qa <= a after 10 ns when to_x01(p1) = '0' else
        (others => 'Z') after 10 ns when to_x01(p1) = '1' else (others => 'X') after 10 ns;
  qb <= b after 10 ns when to_x01(p19) = '0' else
        (others => 'Z') after 10 ns when to_x01(p19) = '1' else (others => 'X') after 10 ns;
  (p18, p16, p14, p12) <= qa;
  (p9, p7, p5, p3) <= qb;
end;
```

'541: eight in a row, on when both enables are low. '540 inverts.

```vhdl
architecture model of ls541 is
  signal a, q: std_logic_vector(0 to 7);
  signal off: std_logic;
begin
  a <= to_x01(p2 & p3 & p4 & p5 & p6 & p7 & p8 & p9);
  off <= to_x01(p1) or to_x01(p19);
  q <= a after 10 ns when off = '0' else
       (others => 'Z') after 10 ns when off = '1' else (others => 'X') after 10 ns;
  (p18, p17, p16, p15, p14, p13, p12, p11) <= q;
end;
```

## Bus transceiver

'245: pin 19 low = on, pin 1 **high = from A (pins 2 to 9) to B (18 to 11)**. An unknown direction makes both sides unknown, as two chips that drive against each other do.

```vhdl
architecture model of ls245 is
  signal a, b: std_logic_vector(0 to 7);
begin
  a <= to_x01(p2 & p3 & p4 & p5 & p6 & p7 & p8 & p9);
  b <= to_x01(p18 & p17 & p16 & p15 & p14 & p13 & p12 & p11);
  process (all)
    variable to_a, to_b: std_logic_vector(0 to 7);
  begin
    to_a := (others => 'Z');
    to_b := (others => 'Z');
    if to_x01(p19) = '0' and to_x01(p1) = '1' then
      to_b := a;
    elsif to_x01(p19) = '0' and to_x01(p1) = '0' then
      to_a := b;
    elsif to_x01(p19) /= '1' then            -- on, or perhaps on, and no direction
      to_a := (others => 'X');
      to_b := (others => 'X');
    end if;
    (p2, p3, p4, p5, p6, p7, p8, p9) <= to_a after 10 ns;
    (p18, p17, p16, p15, p14, p13, p12, p11) <= to_b after 10 ns;
  end process;
end;
```

## Gates

'04 and '14, six inverters:

```vhdl
architecture model of ls04 is
begin
  p2  <= not to_x01(p1)  after 5 ns;
  p4  <= not to_x01(p3)  after 5 ns;
  p6  <= not to_x01(p5)  after 5 ns;
  p8  <= not to_x01(p9)  after 5 ns;
  p10 <= not to_x01(p11) after 5 ns;
  p12 <= not to_x01(p13) after 5 ns;
end;
```

'07, six buffers with an open drain. They pull low or let go, and never drive high. '06 lets go for a low input: exchange `'0'` and `'1'` after `when`.

```vhdl
architecture model of ls07 is
  function pull(a: std_logic) return std_logic is
  begin
    case to_x01(a) is
      when '0' => return '0';
      when '1' => return 'Z';
      when others => return 'X';
    end case;
  end;
begin
  p2  <= pull(p1)  after 10 ns;
  p4  <= pull(p3)  after 10 ns;
  p6  <= pull(p5)  after 10 ns;
  p8  <= pull(p9)  after 10 ns;
  p10 <= pull(p11) after 10 ns;
  p12 <= pull(p13) after 10 ns;
end;
```

'08, four AND gates. For '00 write `nand`, for '32 `or`, for '86 `xor`. **A '02 has its outputs on 1, 4, 10, and 13**, not on 3, 6, 8, and 11.

```vhdl
architecture model of ls08 is
begin
  p3  <= to_x01(p1)  and to_x01(p2)  after 5 ns;
  p6  <= to_x01(p4)  and to_x01(p5)  after 5 ns;
  p8  <= to_x01(p9)  and to_x01(p10) after 5 ns;
  p11 <= to_x01(p12) and to_x01(p13) after 5 ns;
end;
```

## Decoder and comparator

'138: the address is on 1, 2, 3 with the **lowest bit on 1**. On when 4 and 5 are low and 6 is high. The outputs go down from Y0 on 15, and Y7 is on 7. '238 has high outputs.

```vhdl
library ieee; use ieee.numeric_std.all;
architecture model of ls138 is
  signal y: std_logic_vector(0 to 7);
begin
  process (all)
    variable is_on: std_logic;
    variable code: std_logic_vector(2 downto 0);
  begin
    is_on := not to_x01(p4) and not to_x01(p5) and to_x01(p6);
    code := to_x01(p3 & p2 & p1);
    y <= (others => '1');
    if is_on = 'X' or (is_on = '1' and is_x(code)) then
      y <= (others => 'X');
    elsif is_on = '1' then
      y(to_integer(unsigned(code))) <= '0';
    end if;
  end process;
  (p15, p14, p13, p12, p11, p10, p9, p7) <= y after 10 ns;
end;
```

'688: pin 19 is low when both words are the same and pin 1 is low.

```vhdl
architecture model of ls688 is
  signal p, q: std_logic_vector(0 to 7);
begin
  p <= to_x01(p2 & p4 & p6 & p8 & p11 & p13 & p15 & p17);
  q <= to_x01(p3 & p5 & p7 & p9 & p12 & p14 & p16 & p18);
  p19 <= '1' after 15 ns when to_x01(p1) = '1' else
         'X' after 15 ns when is_x(p) or is_x(q) or is_x(to_x01(p1)) else
         '0' after 15 ns when p = q else '1' after 15 ns;
end;
```

## Latches and registers

They begin with `'X'`: what a register holds after power-up is not known. When the test reports these nets as unknown, ask what the board does in that time. When it does not matter, load them in the first 50 ns, or pass a longer `settle`.

'573: transparent while pin 11 is high. Pin 1 low = outputs on.

```vhdl
architecture model of ls573 is
  signal d, held, q: std_logic_vector(0 to 7) := (others => 'X');
begin
  d <= to_x01(p2 & p3 & p4 & p5 & p6 & p7 & p8 & p9);
  process (all)
  begin
    if to_x01(p11) = '1' then
      held <= d;
    elsif to_x01(p11) = 'X' then
      held <= (others => 'X');
    end if;
  end process;
  q <= held after 10 ns when to_x01(p1) = '0' else
       (others => 'Z') after 10 ns when to_x01(p1) = '1' else (others => 'X') after 10 ns;
  (p19, p18, p17, p16, p15, p14, p13, p12) <= q;
end;
```

'373: the same function, with inputs and outputs in turns along the package.

```vhdl
architecture model of ls373 is
  signal d, held, q: std_logic_vector(0 to 7) := (others => 'X');
begin
  d <= to_x01(p3 & p4 & p7 & p8 & p13 & p14 & p17 & p18);
  process (all)
  begin
    if to_x01(p11) = '1' then
      held <= d;
    elsif to_x01(p11) = 'X' then
      held <= (others => 'X');
    end if;
  end process;
  q <= held after 10 ns when to_x01(p1) = '0' else
       (others => 'Z') after 10 ns when to_x01(p1) = '1' else (others => 'X') after 10 ns;
  (p2, p5, p6, p9, p12, p15, p16, p19) <= q;
end;
```

'574: takes its inputs at the rising edge of pin 11. A '374 has the pins of the '373.

```vhdl
architecture model of ls574 is
  signal d, held, q: std_logic_vector(0 to 7) := (others => 'X');
begin
  d <= to_x01(p2 & p3 & p4 & p5 & p6 & p7 & p8 & p9);
  held <= d when rising_edge(p11);
  q <= held after 10 ns when to_x01(p1) = '0' else
       (others => 'Z') after 10 ns when to_x01(p1) = '1' else (others => 'X') after 10 ns;
  (p19, p18, p17, p16, p15, p14, p13, p12) <= q;
end;
```

'74: two flip-flops. Clear (1, 13) and set (4, 10) are low when they act, and must not float.

```vhdl
architecture model of ls74 is
  signal q, n_q: std_logic_vector(1 to 2) := (others => 'X');
  procedure flip(signal n_clear, d, clock, n_set: in std_logic; signal q, n_q: out std_logic) is
    variable acts: std_logic_vector(1 to 2);
  begin
    acts := to_x01(n_clear & n_set);
    if acts = "00" then
      q <= '1'; n_q <= '1';
    elsif acts = "01" then
      q <= '0'; n_q <= '1';
    elsif acts = "10" then
      q <= '1'; n_q <= '0';
    elsif is_x(acts) then
      q <= 'X'; n_q <= 'X';
    elsif rising_edge(clock) then
      q <= to_x01(d); n_q <= not to_x01(d);
    end if;
  end;
begin
  flip(p1, p2, p3, p4, q(1), n_q(1));
  flip(p13, p12, p11, p10, q(2), n_q(2));
  (p5, p9) <= q after 10 ns;
  (p6, p8) <= n_q after 10 ns;
end;
```

## Shift registers

'595: data on 14, shift at the rising edge of 11, show at the rising edge of 12. The first bit that goes in ends at Q7 (pin 7), and Q7S (pin 9) feeds the next chip. Pin 10 low clears the chain, not the outputs. **Until the first edge on 12 the outputs are unknown**: a pull-up on pin 13 keeps relays and gates off until then.

```vhdl
architecture model of ls595 is
  signal chain, shown, q: std_logic_vector(0 to 7) := (others => 'X');
begin
  process (p10, p11)
  begin
    if to_x01(p10) = '0' then
      chain <= (others => '0');
    elsif rising_edge(p11) then
      chain <= to_x01(p14) & chain(0 to 6);
    end if;
  end process;
  shown <= chain when rising_edge(p12);
  q <= shown after 10 ns when to_x01(p13) = '0' else
       (others => 'Z') after 10 ns when to_x01(p13) = '1' else (others => 'X') after 10 ns;
  p9 <= chain(7) after 10 ns;
  (p15, p1, p2, p3, p4, p5, p6, p7) <= q;
end;
```

'165: loads while pin 1 is low, shifts at the rising edge of 2 while 15 is low. **D7 (pin 6) comes out first**, before any clock.

```vhdl
architecture model of ls165 is
  signal d, chain: std_logic_vector(0 to 7) := (others => 'X');
  signal clock: std_logic;
begin
  d <= to_x01(p11 & p12 & p13 & p14 & p3 & p4 & p5 & p6);
  clock <= to_x01(p2) or to_x01(p15);
  process (p1, d, clock)
  begin
    if to_x01(p1) = '0' then
      chain <= d;
    elsif rising_edge(clock) then
      chain <= to_x01(p10) & chain(0 to 6);
    end if;
  end process;
  p9 <= chain(7) after 10 ns;
  p7 <= not chain(7) after 10 ns;
end;
```

## Transistors

An N-MOSFET with gate 1, source 2, drain 3, as in SOT-23. With the source at ground it is an open drain that inverts. With the gate at the lower supply and a pull-up on each side it is the usual level shifter, which works in both directions. Whoever pulls low first keeps the direction until it lets go.

```vhdl
architecture model of nfet is
begin
  process
    -- The channel needs the gate. The body diode does not: it always pulls the source.
    impure function to_drain return boolean is
    begin
      return to_x01(p1) = '1' and to_x01(p2) = '0';
    end;
  begin
    p2 <= 'Z' after 2 ns;
    p3 <= 'Z' after 2 ns;
    wait for 5 ns;
    while not to_drain and to_x01(p3) /= '0' loop
      wait on p1, p2, p3;
    end loop;
    if to_drain then
      p3 <= '0' after 2 ns;
      while to_drain loop
        wait on p1, p2;
      end loop;
    else
      p2 <= '0' after 2 ns;
      while to_x01(p3) = '0' loop
        wait on p3;
      end loop;
    end if;
  end process;
end;
```

Without the pull-ups both lines float after the transistor lets go, and the answer says so. Many level shifter chips behave in the same way: write one process for each channel. Chips that sense the direction and drive both ways do not fit an open-drain bus with strong pull-ups: read their datasheet.

A bipolar transistor with a base resistor is `p3 <= '0' when to_x01(p1) = '1' else 'Z' after 100 ns;`. The base resistor is a `wire`.

## Supplies and reset

A supply that a model drives must not be named in `high`. Then the test sees the order in which things come up.

Regulator with 1 input, 2 ground, 3 enable, 4 power good (open drain), 5 output:

```vhdl
architecture model of ldo is
  signal good: std_logic := '0';
begin
  good <= '1' after 500 ns when to_x01(p1) = '1' and to_x01(p3) = '1' else '0';
  p5 <= good;
  p4 <= 'Z' after 100 ns when good = '1' else '0';
end;
```

Reset chip with 1 ground, 2 reset (low = reset), 3 supply:

```vhdl
architecture model of supervisor is
begin
  p2 <= '1' after 200 ns when to_x01(p3) = '1' else '0';
end;
```

To let a logic chip depend on its supply, add the pin to its last line: `... when to_x01(p14) = '1' else 'Z'`. This finds a reset or an enable that is used before its supply is there.

## I2C

A line of an open-drain bus has two states: `'0'`, when somebody pulls, and `'H'`, when only the resistor holds it. **A model or a test that writes `'1'` to such a line is wrong:** it hides a missing pull-up and a second device. Write `'Z'` and let go.

A memory with address pins 1, 2, 3, ground 4, data 5, clock 6. It answers to its address, and to nothing else. This is enough to find swapped lines, two devices with the same address, and a missing pull-up. For another chip put its address in place of `"1010"`.

```vhdl
architecture model of ee24 is
begin
  process
    variable own, sent: std_logic_vector(6 downto 0);
    variable bit_8: std_logic;
  begin
    p5 <= 'Z';
    wait until falling_edge(p5) and to_x01(p6) = '1';  -- start
    for i in 6 downto 0 loop
      wait until rising_edge(p6);
      sent(i) := to_x01(p5);
    end loop;
    wait until rising_edge(p6);
    bit_8 := to_x01(p5);                               -- 1 is a read
    own := "1010" & to_x01(p3) & to_x01(p2) & to_x01(p1);
    if sent = own then
      wait until falling_edge(p6);
      p5 <= '0' after 100 ns;                          -- acknowledge
      wait until falling_edge(p6);
    end if;
  end process;
end;
```

The other end, for the test. It goes between `architecture ... is` and `begin`, and `scl` and `sda` start with `'Z'`:

```vhdl
  -- In the test: sends an address, and gives true when somebody answers.
  procedure ask(address: std_logic_vector(6 downto 0);
                signal scl, sda: inout std_logic; found: out boolean) is
    variable bits: std_logic_vector(7 downto 0) := address & '0';
  begin
    sda <= '0'; wait for 5 us;                          -- start
    scl <= '0'; wait for 5 us;
    for i in 7 downto 0 loop
      if bits(i) = '0' then sda <= '0'; else sda <= 'Z'; end if;
      wait for 2 us; scl <= 'Z'; wait for 5 us; scl <= '0'; wait for 3 us;
    end loop;
    sda <= 'Z'; wait for 2 us; scl <= 'Z'; wait for 4 us;
    found := to_x01(sda) = '0';
    wait for 1 us; scl <= '0'; wait for 2 us;
    sda <= '0'; wait for 2 us; scl <= 'Z'; wait for 5 us; -- stop
    sda <= 'Z'; wait for 5 us;
  end;
```

Ask all 128 addresses and compare the list with the one that the firmware expects. That is 14 ms of bus time, so pass `"time": "20ms"`. It runs in less than a second.

## Write your own

1. Take the function table of the datasheet, not the text. Each row is a branch, and the last branch is `'X'`.
2. Read every input through `to_x01`. Then a pull-up counts as high, and a floating or unknown input gives `'X'`.
3. Give each output a delay. Without one a loop through two chips never settles, and `ended` is `unsettled`.
4. An output that is off is `'Z'`, not `'0'`.
5. Leave out what the question does not need: a controller is not a model but the test itself, which drives its nets.
6. Try the model alone before you trust it: name only this part in `part`, and go through the rows of its table.

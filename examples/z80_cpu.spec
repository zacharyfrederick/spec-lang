// Zilog Z80 CPU control-plane, registers, and pure ALU/addressing formulas.

type Registers {
    // Main register bank (F bits: S Z 5 H 3 P/V N C)
    a: u8, f: u8, b: u8, c: u8, d: u8, e: u8, h: u8, l: u8,
    // Alternate (shadow) bank for EX AF,AF' and EXX
    a_alt: u8, f_alt: u8, b_alt: u8, c_alt: u8,
    d_alt: u8, e_alt: u8, h_alt: u8, l_alt: u8,
    // 16-bit index / pointer registers
    ix: u16, iy: u16, sp: u16, pc: u16,
    // Interrupt vector high byte (I) and DRAM refresh counter (R)
    i: u8, r: u8,
    // Interrupt enable flip-flops
    iff1: bool, iff2: bool,
}

// Pure single-expression hardware math helpers (compiled directly, not Holes)
fn half_carry(a: u8, b: u8) -> bool = ((a & 0x0F) + (b & 0x0F)) > 0x0F;
fn im2_addr(i: u8, vec: u8) -> u16 = ((i as u16) << 8) | (vec as u16);
fn is_zero(val: u8) -> bool = val == 0;
fn is_negative(val: u8) -> bool = (val & 0x80) != 0;

enum InterruptMode {
    Im0 -> Im1 on SetIm1 -> Im2 on SetIm2,
    Im1 -> Im0 on SetIm0 -> Im2 on SetIm2,
    Im2 -> Im0 on SetIm0 -> Im1 on SetIm1,
}

enum BusState {
    CpuOwned   -> DmaGranted on BusRqAck,
    DmaGranted -> CpuOwned   on BusRqRelease,
}

enum CpuCycle {
    Reset
        -> FetchM1 on ResetReleased,

    FetchM1
        -> Wait        on WaitAsserted
        -> PrefixFetch on PrefixByte
        -> MemRead     on NeedOperand
        -> MemWrite    on StoreMem
        -> IoRead      on PortIn
        -> IoWrite     on PortOut
        -> Halted      on ExecHalt
        -> NmiAck      on NmiSampled
        -> IntAck      on IntSampled
        -> BusIdle     on YieldForDma
        -> FetchM1     on InstDone,

    PrefixFetch
        -> PrefixFetch on ChainedPrefix
        -> FetchM1     on PrefixDone,

    MemRead
        -> Wait     on WaitAsserted
        -> MemWrite on StoreMem
        -> FetchM1  on CycleDone,

    MemWrite
        -> Wait    on WaitAsserted
        -> FetchM1 on CycleDone,

    IoRead
        -> Wait    on WaitAsserted
        -> FetchM1 on CycleDone,

    IoWrite
        -> Wait    on WaitAsserted
        -> FetchM1 on CycleDone,

    Wait
        -> FetchM1 on WaitReleased,

    Halted
        -> Halted  on HaltRefresh
        -> NmiAck  on NmiSampled
        -> IntAck  on IntSampled
        -> BusIdle on YieldForDma,

    BusIdle
        -> FetchM1 on ResumeFromDma,

    NmiAck
        -> FetchM1 on NmiServiced,

    IntAck
        -> FetchM1 on IntServiced,

    // Active-low RESET overrides every state immediately
    * -> Reset on ResetAsserted,
}

system Z80Control {
    bus: BusState = CpuOwned,
    cycle: CpuCycle = Reset,
    im: InterruptMode = Im0,

    atomic ReleaseReset {
        cycle: Reset -> FetchM1 on ResetReleased;
    }

    atomic GrantDmaFromFetch {
        cycle: FetchM1 -> BusIdle on YieldForDma;
        bus: CpuOwned -> DmaGranted on BusRqAck;
    }

    atomic ReleaseDma {
        bus: DmaGranted -> CpuOwned on BusRqRelease;
        cycle: BusIdle -> FetchM1 on ResumeFromDma;
    }
}

invariant Z80Control {
    // Hardware bus-contention safety: CPU must never drive a bus cycle while DMA holds BUSAK.
    !(bus == DmaGranted && (
        cycle == FetchM1 || cycle == MemRead || cycle == MemWrite ||
        cycle == IoRead  || cycle == IoWrite || cycle == IntAck
    ));
}

// Pure opcode/ALU table holes + external bus I/O holes
fn alu_exec(op: u8, a: u8, operand: u8, flags: u8) -> u16 implement;
effect mem_read(addr: u16) -> u8 implement;
effect mem_write(addr: u16, value: u8) -> Result<(), String> implement;
effect io_read(port: u16) -> u8 implement;
effect io_write(port: u16, value: u8) -> Result<(), String> implement;

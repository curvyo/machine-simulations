# Renode spike (2026-12-13): commands and files

Appendix to [ADR vy7t](../adr/vy7t-mcu-emulation-for-firmware-without-a-pc-build.md). The spike ran in a temporary
directory that is gone; this page keeps what is needed to repeat it. Host: Arch Linux x86_64, no root.

## Tools and firmware (sha256)

| Item | Source | sha256 |
|---|---|---|
| Renode v1.17.1 portable (`renode-1.17.1.linux-portable.tar.gz`; `./renode --version`: build `1.17.1+20261123gite91f8232b`, .NET 10.0.15) | Renode GitHub release | `ac94177678f0ad8f76f0a95bb1b8ad666b448d9a71545b1a06c80b3a847f8d9c` |
| xPack arm-none-eabi-gcc 15.2.1-1.1 (only `nm`/`objdump`) | xPack release | `da6a49ad4003944b823c6c93702a8787c922ab34bd7e918ec0eaf6933a9b1ff6` |
| SmoothieV2 v1.0.12 `smoothiev2.bin` | SmoothieV2 release | `755fdebee168bab984e0f09b3b31059ea65656d75a7996dbc95315b2c5c1f13d` |
| SmoothieV2 v1.0.12 `smoothiev2.elf` (symbols only) | SmoothieV2 release | `8ad418cf5ab164fedc12656a3532c6809891c235c4193bd8dc97c6c483233839` |
| SmoothieV2 `ConfigSamples/config-cnc.ini` | SmoothieV2 repository | `f376976a32bdc246a3f5f5b60630b1d7cead63f92db3b106c851c774f5bda3cc` |
| Smoothieware v1 edge `FirmwareBin/firmware-cnc-latest.bin` | Smoothieware repository | `2d0e4b0ca7cba44deaac3a81b2b414d02d9284951e53352cb0bc8890a33b702b` |
| Duet3D RRF 3.7.1 `Duet3Firmware_MB6HC.bin` | Duet3D release | `3fc553ea7a07bcc6c0d32e77a44b49f6561b7d1a031069fcc5fd51186dc5dd65` |
| RRF STM32 port v3.6.4 `STM32RepRapFirmwareSBC.zip` | gloomyandy (TeamGloomy) release | `b9858578765a5d20c82a9ada8d6eae0ee061af77bd1a3ada6a3a46ee0a9dc022` |
| from it: `firmware_skr3_h743.bin` (linked at `0x08020000`) | | `d3c85bfdec5db0ef3a6bf297724e0fdd87e780b5dafb6001a21204abda5de477` |

The SD image is FAT32 (`mkfs.fat -F 32 -C sv2.img 65536`, files copied with pyfatfs 1.1.0) and holds `config.ini` =
`config-cnc.ini` with exactly two changes: `alpha/beta/gamma.driver = external` and `common.check_driver_errors = false`.

## SmoothieV2 machine (`sv2_machine.resc`)

The real board is an STM32H745; Renode's `stm32h743.repl` runs the Cortex-M7 core only. `LoadELF` must not be used:
it zero-fills the NOBITS segments at their flash load address and corrupts the image (later BusFault in
`TIM3_IRQHandler`); load the `.bin` and take only the symbols from the ELF.

```text
include $idma_cs
using sysbus
mach create "sv2"
machine LoadPlatformDescription @platforms/cpus/stm32h743.repl
sysbus Unregister sysbus.sdmmc
machine LoadPlatformDescriptionFromString "sdmmcx: SD.STM32HSDMMC_IDMA @ sysbus 0x52007000 { IRQ -> nvic@49 }"
cpu PerformanceInMips 480
logLevel 3 nvic
sysbus LoadBinary $bin 0x08000000
sysbus LoadSymbolsFrom $elf
cpu VectorTableOffset 0x08000000
machine SdCardFromFile $img sysbus.sdmmcx 67108864 False "SDMMC"
usart2 CreateFileBackend $out_usart2 true
emulation SetAdvanceImmediately true
```

`SetAdvanceImmediately true` lets virtual time run as fast as the host can; without it Renode paces to real time
(the stock SAM E70 Zephyr demo: 5 s virtual in 5.0 s host).

## IDMA for the STM32H7 SD controller (`STM32HSDMMC_IDMA.cs`)

Stock `STM32HSDMMC` has `IDMAEN`, `IDMABASE0/1` and `IDMABSIZE` only as tags, so the card answers commands but block
reads hang. The spike copied Renode's MIT `STM32SDMMC` model into a class `STM32HSDMMC_IDMA`, loaded at run time with
`include`, and added about 40 lines of single-buffer IDMA. The essential part:

```csharp
RegistersCollection.DefineRegister(0x50).WithFlag(0, out idmaEnable, name: "IDMAEN").WithFlag(1, name: "IDMABMODE").WithFlag(2, name: "IDMABACT");
RegistersCollection.DefineRegister(0x54).WithValueField(0, 32, name: "IDMABSIZE");
RegistersCollection.DefineRegister(0x58).WithValueField(0, 32, out idmaBase0, name: "IDMABASE0");
RegistersCollection.DefineRegister(0x5C).WithValueField(0, 32, name: "IDMABASE1");

// in ProcessRead:
if(idmaEnable.Value)
{
    var data = sdCard.ReadData(ignoreBlockSize ? length : Math.Min(BlockSize, length));
    sysbus.WriteBytes(data, (ulong)idmaBase0.Value);
    rxFifoE.Value = true; rxFifoHF.Value = false;
    dataEnd.Value = true; dBckEnd.Value = true;
    UpdateInterrupts();
    return;
}
// in ProcessWrite:
if(idmaEnable.Value)
{
    var n = ignoreBlockSize ? length : Math.Min(BlockSize, length);
    RegisteredPeripheral.WriteData(sysbus.ReadBytes((ulong)idmaBase0.Value, (int)n));
    dataEnd.Value = true; dBckEnd.Value = true;
    UpdateInterrupts();
    return;
}
```

The interrupt clear bits for IDMATE/IDMABTC (ICR bits 27, 28) are plain flags so that the HAL's writes do not log.

## Step tap (`tap.py`, `tap_sv2.py`)

A Python hook on each GPIO pin's state change writes one line per edge:
`<instructions*1000/MIPS> <executed instructions> <virtual time> <pin> <level>`; the virtual time (column 3) is the
time stamp used.

```python
import clr
from System import Action
from Antmicro.Renode.Core import EmulationManager
from Antmicro.Renode.Peripherals import IPeripheral
mach = list(EmulationManager.Instance.CurrentEmulation.Machines)[0]
def get(name):
    r = clr.Reference[IPeripheral]()
    mach.TryGetByName[IPeripheral](name, r)
    return r.Value
cpu = get("sysbus.cpu")
tap_file = open(TAP_OUT, "w")
def make(name):
    def cb(level):
        t = mach.LocalTimeSource.ElapsedVirtualTime
        n = cpu.ExecutedInstructions
        tap_file.write("%d %d %s %s %d\n" % (n * 1000 // TAP_MIPS, n, str(t), name, 1 if level else 0))
        tap_file.flush()
    return cb
for port, pin, name in TAP_PINS:
    get("sysbus." + port).Connections[pin].AddStateChangedHook(Action[bool](make(name)))
```

```python
# tap_sv2.py: SmoothieV2 pins
TAP_PINS = [("gpioPortD", 3, "X_STEP"), ("gpioPortD", 4, "X_DIR"), ("gpioPortK", 2, "Y_STEP"),
            ("gpioPortG", 2, "Y_DIR"), ("gpioPortG", 3, "Z_STEP"), ("gpioPortG", 4, "Z_DIR"), ("gpioPortH", 13, "ENN")]
TAP_MIPS = 480
```

## Run with G-code and the timer fix

G-code goes in over USART2 (Smoothie's debug console) as monitor commands, one `usart2 WriteChar <byte>` per
character of `G91\n` and `G1 X0.5 Y0.25 F600\n`. The run (paths shortened):

```text
./renode --disable-xwt --console -e "$idma_cs=@STM32HSDMMC_IDMA.cs; $elf=@smoothiev2.elf; $bin=@smoothiev2.bin;
  $img=@sv2.img; $out_usart2=@usart2.txt; include @sv2_machine.resc;
  python \"TAP_OUT='tap.txt'\"; include @tap_sv2.py; include @tap.py;
  emulation RunFor \"3\";
  timer3 Frequency 200000000; timer4 Frequency 200000000;
  usart2 WriteChar 71; ... usart2 WriteChar 10;
  emulation RunFor \"1\"; machine ElapsedVirtualTime; quit"
```

Without the two `Frequency` lines the step timer runs from 64 MHz instead of 200 MHz (see the ADR).

## Other targets (all stopped early)

```text
# RRF STM32 port, firmware_skr3_h743.bin behind the 128 KiB bootloader
include $idma_cs
using sysbus
mach create "rrf"
machine LoadPlatformDescription @platforms/cpus/stm32h743.repl
sysbus Unregister sysbus.sdmmc
machine LoadPlatformDescriptionFromString "sdmmcx: SD.STM32HSDMMC_IDMA @ sysbus 0x52007000 { IRQ -> nvic@49 }"
sysbus Unregister sysbus.adcM1S2
machine LoadPlatformDescriptionFromString "adcstub: Memory.MappedMemory @ sysbus 0x40022000 { size: 0x400 }"
cpu PerformanceInMips 480
sysbus LoadBinary $bin 0x08020000
cpu VectorTableOffset 0x08020000
machine SdCardFromFile $img sysbus.sdmmcx 67108864 False "SDMMC"
usart1 CreateFileBackend $out_uart true
emulation SetAdvanceImmediately true
machine LoadPlatformDescriptionFromString "usb_uart: USB.USB_UART @ sysbus"
usb_uart Register usb2 0
usb_uart CreateFileBackend $out_usb true

# Duet 3 MB6HC, RRF 3.7.1, on the stock SAM E70 platform
mach create "duet"
machine LoadPlatformDescription @platforms/cpus/sam_e70.repl
cpu PerformanceInMips 300
cpu NumberOfMPURegions 16
sysbus LoadBinary $bin 0x00400000
cpu VectorTableOffset 0x00400000
usart0 CreateFileBackend $out_uart true
emulation SetAdvanceImmediately true
```

```text
// lpc1769.repl: minimal LPC1769 for Smoothieware v1 (core, memories, UART0 only; the rest unmapped on purpose)
cpu: CPU.CortexM @ sysbus
    cpuType: "cortex-m3"
    nvic: nvic
nvic: IRQControllers.NVIC @ sysbus 0xE000E000
    -> cpu@0
flash: Memory.MappedMemory @ sysbus 0x00000000
    size: 0x80000
sram: Memory.MappedMemory @ sysbus 0x10000000
    size: 0x8000
ahbsram: Memory.MappedMemory @ sysbus 0x2007C000
    size: 0x8000
bootrom: Memory.MappedMemory @ sysbus 0x1FFF0000
    size: 0x2000
uart0: UART.NS16550 @ sysbus 0x4000C000
    wideRegisters: true
    -> nvic@5
```

Smoothie v1 `firmware-cnc-latest.bin` was loaded at `0x00004000` (behind the 16 KiB bootloader) with
`cpu PerformanceInMips 120`.

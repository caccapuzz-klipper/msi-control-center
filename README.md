# MSI Control Center (Debloated Edition)

Alternativa nativa, leggera e open-source in **Rust** (`eframe` / `egui` + Win32) a MSI Center e YAMDCC per portatili MSI **Gen 1** e **Gen 2** (testata su **MSI Pulse 17 B13VGK** / `MS-17L5`).

Zero telemetria invasiva, zero servizi bloatware in background, consumo minimo di RAM in System Tray e accesso hardware sicuro tramite driver firmato **PawnIO**.

---

## Funzionalità Principali

- **Dashboard & Telemetria Live**: temperatura CPU (con filtro anti-spike PECI 13th/14th Gen) e GPU (NVIDIA NVML), RPM ventole animati, utilizzo CPU/VRAM/RAM, stato batteria e grafici storici interattivi con crosshair su hover.
- **Curve Ventole EC (7 punti)**: editor grafico interattivo con banda di isteresi (`T↑` / `T↓`), preset (`Silenzioso`, `Bilanciato`, `Gaming`, `Max Cooling`), **Cooler Boost**, collegamento CPU+GPU, copia curva e import/export **YAMDCC XML (v1/v2)**.
- **Scenari & Salute Batteria**: Switch Shift Mode (`Extreme Performance`, `Balanced`, `Silent`, `Super Battery`), limite ricarica (`50–100%`), **Salute Batteria reale Win32 IOCTL** (capacità Design/Attuale, usura %, cicli, Watt istantanei — 0 accessi EC), `CPU Turbo Boost` (PowrProf) e `Thermal Watchdog`.
- **Gaming Booster**: attivazione automatica o manuale su lista giochi/app (scanner **Steam / Epic** integrato), pulizia profonda RAM (`Standby List` + `Working Set`), piano energetico `Ultimate Performance` senza duplicati, `CPU Core Unparking`, timer kernel `0.5 ms`, blocco tasto Windows (`WH_KEYBOARD_LL`), pausa servizi Windows con ripristino automatico all'uscita e popup tachimetro animato disattivabile.
- **Mystic Light 4-Zone RGB Studio**: interfaccia ispirata a Fnatic OP con tastiera interattiva a 4 zone (`1462:16xx` USB HID), **Color Wheel circolare HSV + R/G/B**, profili personalizzabili, preset 1-click, anteprima live senza scrittura flash (`P_SAVE` solo su salvataggio) ed effetto `Termico Live`.
- **Overlay HUD & Crosshair Nativi Win32**: overlay Always-on-Top implementato con `UpdateLayeredWindow` (DIBSection 32-bit BGRA premoltiplicato) per **zero lag**, opacità hardware DWM reale (`10%–100%`), drag nativo quando sbloccato e tracking FPS/Frametime/1% Low reale via **ETW (`Microsoft-Windows-DXGI`)** con blacklist anti-cheat.
- **Display & True Color**: cambio rapido refresh rate supportato e profili colore/gamma (`Default`, `Gamer`, `Anti-Blue`, `Cinema`, `Ufficio`, `Personalizzato`).
- **Smart Scenario (AC/Batteria)**: cambio automatico scenario, curva ventole e refresh rate tra alimentazione AC e batteria.
- **Hardware, EC Inspector & CLI**: `Win/Fn Swap`, webcam hardware lock, monitor processi su dGPU, scorciatoie globali (`Ctrl+Alt+B/F/H/L`), dump esadecimale 16×16 on-demand dei registri EC e CLI dedicata (`msi-control-cli`).

---

## Sicurezza Hardware & ACPI

- **Driver firmato PawnIO (`LpcACPIEC`)**: compatibile con Windows 10/11 e Core Isolation (HVCI).
- **Zero polling EC in System Tray**: quando la finestra e l'HUD sono chiusi, l'app non effettua accessi alle porte EC `0x62/0x66`.
- **Sincronizzazione EC sicura**: attesa `wait_ec_idle()` su `EC_BUSY_MASK` senza svuotamento distruttivo del buffer `ACPI.sys`, e dump 256B eseguito solo on-demand.

---

## Struttura del Workspace

```text
├── assets/                   # Icona app (.ico, .png, .rgba)
├── crates/
│   ├── msi-ec-core/          # Core EC, backend (PawnIO/WinRing0/WMI2/Mock), telemetria, moduli
│   ├── msi-control-gui/      # Applicazione desktop GUI + System Tray + Overlay nativo Win32
│   └── msi-control-cli/      # Utility a riga di comando
└── installer/
    ├── build_release.ps1     # Script build release + Portable ZIP + Inno Setup 6
    └── MSIControlCenter.iss  # Script installer Windows
```

---

## Download

Scarica l'installer o la versione portable dalla pagina **[Releases](https://github.com/caccapuzz-klipper/msi-control-center/releases)**:
- `MSI-Control-Center-Setup-v0.1.0.exe` (include l'installazione opzionale di PawnIO e avvio automatico)
- `MSI-Control-Center-Portable-v0.1.0.zip`

---

## Compilazione da Sorgente

Requisiti: Windows 10/11 x64, Rust toolchain (`x86_64-pc-windows-gnu`), e (opzionale per l'installer) Inno Setup 6.

```powershell
# Esegui i test unitari
cargo test --workspace

# Verifica lint / clippy
cargo clippy --workspace --all-targets

# Compila GUI + CLI + Portable ZIP + Installer Setup (.exe)
.\installer\build_release.ps1
```

---

## Licenza

Distribuito sotto licenza **GPL-3.0-or-later**.

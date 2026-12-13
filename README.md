<div align="center">

<img src="src-tauri/icons/icon.png" alt="Local Dev Services Logo" width="128" height="128" />

# Local Dev Services

**A fast, cross-platform local development service manager built with Rust & Tauri v2**

[![Rust](https://img.shields.io/badge/Rust-000000?style=flat-square&logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![Tauri v2](https://img.shields.io/badge/Tauri-v2-24C8D8?style=flat-square&logo=tauri&logoColor=white)](https://v2.tauri.app/)
[![macOS](https://img.shields.io/badge/macOS-Apple%20Silicon%20%26%20Intel-000000?style=flat-square&logo=apple&logoColor=white)](https://www.apple.com/macos/)
[![Windows](https://img.shields.io/badge/Windows-0078D6?style=flat-square&logo=windows&logoColor=white)](https://www.microsoft.com/windows)
[![Linux](https://img.shields.io/badge/Linux-FCC624?style=flat-square&logo=linux&logoColor=black)](https://www.kernel.org/)

*Install and manage current-user local development services natively across macOS, Linux, and Windows — without Docker Desktop or root/Administrator privileges.*

<br />

[![Download](https://img.shields.io/badge/Download-Latest%20Release-2EA44F?style=for-the-badge&logo=github&logoColor=white)](https://github.com/lamminhthien-org/homebrew-dev-service/releases)

<br />

![Local Dev Services Overview](docs/screenshots/screenshot-1.png)

</div>

---

## Screenshots

<table>
  <tr>
    <td align="center" width="50%">
      <img src="docs/screenshots/screenshot-2.png" alt="Service Management" />
    </td>
    <td align="center" width="50%">
      <img src="docs/screenshots/screenshot-3.png" alt="Service Details & Logs" />
    </td>
  </tr>
  <tr>
    <td align="center" width="50%" colspan="2">
      <img src="docs/screenshots/screenshot-4.png" alt="Configuration & Safety" />
    </td>
  </tr>
</table>

## Supported Platforms & Per-OS Backends

Each OS has its own dedicated, isolated Rust handler module under [`src-tauri/src/platforms/`](./src-tauri/src/platforms/) sharing a common `PlatformBackend` trait and core safety utilities:

| Platform | Rust Module | Package Manager | Service Lifecycle & Login Start | Cerbos Login Service |
| :--- | :--- | :--- | :--- | :--- |
| **macOS** | `src-tauri/src/platforms/macos.rs` | Homebrew (`brew`) | `brew services` (`~/Library/LaunchAgents`) | App-owned `launchd` user plist + ownership receipt |
| **Linux** | `src-tauri/src/platforms/linux.rs` | Linuxbrew (`brew`) | `brew services` (`~/.config/systemd/user`) | App-owned `systemd --user` unit + ownership receipt |
| **Windows** | `src-tauri/src/platforms/windows.rs` | Scoop (`scoop`) | User-space process supervisor + Windows Scheduled Tasks (`\LocalDevServices\*`) | App-owned Scheduled Task + ownership receipt |

## Project Layout

```text
local-dev-services/
├── docs/
│   └── screenshots/            # Application screenshots
├── src/                        # React 19 + TypeScript + Tailwind CSS v4 frontend
│   ├── api/tauri.ts            # Typed Tauri IPC invocations
│   ├── types/models.ts         # Shared TypeScript data contracts
│   ├── components/             # Modular UI panels, service cards, and safety modals
│   └── test/App.test.tsx       # Vitest + React Testing Library UI suite
└── src-tauri/                  # Rust backend
    ├── icons/                  # Application icons
    └── src/
        ├── commands.rs         # Tauri IPC commands & state management
        ├── models.rs           # Shared Serde structs/enums
        ├── core/               # Cross-platform adapters (Temporal, 128 KiB LogReader, Inspector, Validation, Brew helpers)
        └── platforms/          # Separate OS backend modules
            ├── macos.rs
            ├── linux.rs
            └── windows.rs
```

## Prerequisites

- **Node.js** 20+ and `npm`
- **Rust** stable toolchain (`cargo`, `rustc`)
- **Linux only** (for building Tauri WebKitGTK window):
  ```sh
  sudo apt-get update
  sudo apt-get install -y libwebkit2gtk-4.1-dev build-essential curl wget file libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev patchelf
  ```
- **Windows**: Microsoft Edge WebView2 (pre-installed on Windows 10/11) and Visual Studio C++ Build Tools.

## Development & Building

Install frontend dependencies:

```sh
npm install
```

Run in development mode (opens the native desktop window with hot-reload):

```sh
npm run tauri dev
```

Build native desktop bundles (`.dmg`/`.app` on macOS, `.deb`/`.AppImage`/`.rpm` on Linux, `.msi`/`.exe` on Windows):

```sh
npm run tauri build
```

## Running Tests

Run both frontend and Rust test suites (all macOS, Linux, and Windows adapter unit tests run on any host OS using mocked command & process runners):

```sh
# Frontend Vitest suite & TypeScript build check
npm run test
npm run build

# Rust Core + macOS + Linux + Windows backend unit tests
cd src-tauri && cargo test
```

## Safety & Security Model

- **Current-user scope only**: Root/SYSTEM services are excluded and never modified; no sudo or UAC elevation is performed by the app.
- **Exclusive ownership receipts**: App-managed login services (such as Cerbos on `launchd`, `systemd --user`, or Windows `schtasks`) use exclusive file creation and cryptographic UUID tokens so pre-existing user jobs are never overwritten or stopped.
- **Prefix symlink containment**: Binaries launched directly by the app (Temporal dev server and Cerbos) are canonicalized and verified to reside inside the active package manager prefix.
- **Secret protection**: Candidate configuration paths (`postgresql.conf`, `my.cnf`/`my.ini`, `redis.conf`, `server.properties`) are checked for existence without reading file contents, and failed package manager stderr is withheld from UI banners.
- **Bounded log snapshots**: Service log views read at most the trailing **128 KiB** of verified regular files.

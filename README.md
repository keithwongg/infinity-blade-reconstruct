# Infinity Blade — Rust + WebAssembly Reconstruction

A browser-playable Rust + WebAssembly (`wgpu` WebGPU / WebGL2) engine that streams, decodes, and renders Unreal Engine 3 assets directly from a local **Infinity Blade** APK (`infinity-blade-1-0-12.apk`) on demand — including 3D arenas, sky domes, skinned Titans & Hero gear, animations, combat notifies, UI textures, music, and voiced story cutscenes.

> **Assets Note:** No proprietary game files (`.apk` / `.xxx`) are included in this repository. You must supply your own `infinity-blade-1-0-12.apk` locally.

## Prerequisites

- **Rust** (edition 2024, `rustc` ≥ 1.85) with the `wasm32-unknown-unknown` target:
  ```bash
  rustup target add wasm32-unknown-unknown
  ```
- **wasm-pack**:
  ```bash
  cargo install wasm-pack
  ```
- **Python 3** (used by the built-in Range-capable static server `tools/serve.py`)
- A local copy of `infinity-blade-1-0-12.apk`

## Quick Start

1. **Build the WebAssembly bundle** (`pkg/`):
   ```bash
   wasm-pack build --target web --release
   ```

2. **Start the local HTTP server** (supports HTTP `Range` requests for instant streaming):
   ```bash
   python3 tools/serve.py 8080
   ```

3. **Play in your browser:**
   - Open [http://localhost:8080/](http://localhost:8080/).
   - **Auto-load:** If `infinity-blade-1-0-12.apk` is placed in the repository root, the game detects and streams it automatically over HTTP Range requests.
   - **Manual load:** Otherwise, drag-and-drop or click the APK bar on the title screen to select your local `.apk` file (streamed lazily via `File.slice` — never loaded whole into RAM).

## Controls

| Action | Mouse / Touch | Keyboard |
|---|---|---|
| **Slash / Parry** | Click-drag / swipe across viewport | — |
| **Sword Clash** | Tap / click rapidly | `Space` / `S` (tap) |
| **Block (Shield)** | Hold **BLOCK** button | Hold `S` or `Space` |
| **Dodge Left / Right** | Tap **❮** / **❯** | `A` / `←` and `D` / `→` |
| **Super Attack** | Tap **SUPER** gauge | `Q` |
| **Cast Magic Ring** | Tap **MAGIC** gauge | `E` |
| **Explore / Look** | Drag to look, tap glowing rings | `Space` / `Enter` to advance |
| **Character / Store / Free Duel** | **Character** button | `Esc` |

## Additional Tools & Tests

- **UE3 Package Explorer:** Visit [http://localhost:8080/tools/explorer/](http://localhost:8080/tools/explorer/) while `tools/serve.py` is running to inspect `.xxx` exports, names, and imports from the APK.
- **CLI Asset Extractor (`ib-extract`):**
  ```bash
  cargo run --bin ib-extract -- infinity-blade-1-0-12.apk
  ```
- **Unit Tests** (no APK required):
  ```bash
  cargo test
  ```
- **Real-APK Integration Tests** (requires local `infinity-blade-1-0-12.apk`, or set `IB_APK_PATH=/path/to/file.apk`):
  ```bash
  cargo test --test apk_integration -- --ignored --nocapture
  ```

## Project Layout

- `src/zip.rs` — Zero-copy lazy STORE ZIP reader (EOCD, central directory, local offsets).
- `src/ue3/` — Pure-Rust (`#![forbid(unsafe_code)]`) UE3 v788/1 parsers: packages, tagged properties, ASTC/RGBA/zlib textures, materials (`MLM_Unlit`), `StaticMesh` & `LevelScene` (`InterpActor` sky domes, `StaticLightCollectionActor`), `SkeletalMesh` CPU skinning, `AnimSet`/`AnimSequence` pose evaluation & notifies, and `SoundNodeWave` WAV extraction.
- `src/game_data.rs`, `src/campaign.rs`, `src/combat.rs` — APK catalog parser (157 items, 30 bosses, 7 arenas), rotating Bloodlines, branching God King endings & Secret Underground Vault progression, and swipe/parry/clash combat state machine.
- `src/scene.rs`, `src/renderer.rs`, `src/game_wasm.rs` — Over-the-shoulder duel framing, `wgpu` 31 WebGPU/WebGL2 renderer (mipmaps, normal perturbation, ACES filmic tone-mapping + sRGB output), and `wasm-bindgen` runtime.
- `index.html`, `game.js` — Browser HUD, 2D parry/slash VFX canvas, Web Audio voice/SFX/music player, and on-demand APK streamer.
- `tools/serve.py` — Zero-dependency Python HTTP Range server.

## Deployment (Fly.io + GitHub Actions)

Pushes to `master` automatically test, build the release WebAssembly bundle, and deploy to Fly.io (`infinity-blade-reconstruct`) via `.github/workflows/fly-deploy.yml` using `Dockerfile` and `fly.toml`.

One-time setup:
1. Create the Fly app (or use an org-scoped token so the workflow creates it automatically):
   ```bash
   fly apps create infinity-blade-reconstruct --org personal
   fly tokens create deploy -a infinity-blade-reconstruct
   ```
2. Add the token as repository secret `FLY_API_TOKEN` under **Settings → Secrets and variables → Actions** on GitHub.
3. Push to `master` — GitHub Actions provisions the 2 GB `ib_assets` Fly Volume mounted at `/data` and deploys the app.
4. Set an admin upload secret and upload `infinity-blade-1-0-12.apk` once (persists across all future deploys):
   ```bash
   fly secrets set UPLOAD_SECRET="choose-a-strong-password" -a infinity-blade-reconstruct
   ```
   Then visit `https://infinity-blade-reconstruct.fly.dev/upload` to either **resume-upload in 4 MB chunks** (safe on slow/unstable connections) or **fetch from a direct download URL** directly on the Fly.io server. Once uploaded, you can optionally unset the secret (`fly secrets unset UPLOAD_SECRET -a infinity-blade-reconstruct`) to disable `/api/upload/*` completely.


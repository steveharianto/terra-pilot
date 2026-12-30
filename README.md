# Terra Pilot

Self-contained Windows chat assistant for live Terraria and tModLoader worlds. It bundles the compiled `TerraMcpBridge.tmod` and `llama-server.exe`, installs and enables the mod in one click, and downloads a small local Qwen2.5 1.5B model on first launch so you can chat offline with no Ollama or API key required.

## Features

- **Built-in local AI:** Bundles `llama.cpp` (`llama-server.exe`) and automatically downloads `Qwen2.5-1.5B-Instruct` (~1.04 GB) once on first open with a progress bar. Runs offline afterward on `127.0.0.1:11435`.
- **One-click mod install:** Installs and enables the bundled `TerraMcpBridge.tmod` inside your tModLoader `Mods` folder.
- **Find biomes and chests:** Locate vanilla and Calamity biomes (Shimmer, Sunken Sea, Abyss, Dungeon, Jungle Temple, and more) or search all chests for an item, with instant Teleport buttons.
- **Live player helpers:** Check state/inventory, give or remove items, teleport to landmarks or coordinates, look up recipes, heal, adjust time/weather, or spawn NPCs.
- **Safe structure building:** Build arenas, skybridges, hellevators, or NPC houses with one-click Undo. Arenas check for overlapping man-made structures first and pause for confirmation before building.
- **Scoped by design:** No boss combat AI, no player movement/dodging automation, and no offline `.wld` or `.plr` file editing.
- **Optional external LLMs:** Presets in Settings also support local Ollama (`qwen2.5:3b`) and OpenRouter (`openrouter/free`).

## Quick Start

1. Download and run the **Terra Pilot** Windows installer (`.exe`).
   - Windows SmartScreen may warn because the installer is unsigned. Click **More info** -> **Run anyway**.
2. Open Terra Pilot. On first launch, the built-in AI banner automatically downloads `Qwen2.5-1.5B-Instruct` (~1.04 GB) and starts it in the background.
3. Click **Install Mod**.
4. Launch **tModLoader**, reload mods if needed, and load a world. The top status pill will turn green and show your world name.
5. Start chatting. To switch to Ollama or OpenRouter instead, open **Settings**.

## Safety Note

Terra Pilot runs all bridge requests strictly over `http://127.0.0.1` using the session token written by `TerraMcpBridge` at `%LOCALAPPDATA%\terra-mcp\bridge.json`. LLM tool calls cannot bypass the arena overlap confirmation gate; only clicking **Build anyway** in the app sends `confirm: true`.

## Development

Prerequisites: Node.js 20+, Rust stable toolchain, and Windows WebView2/MSVC build tools (for desktop bundling).

```bash
npm install
.\scripts\fetch-llama.ps1
npm run build
cargo test --manifest-path src-tauri/Cargo.toml
npx tauri build
```

The NSIS installer outputs to `src-tauri/target/release/bundle/nsis/`.

## License

MIT. See [LICENSE](LICENSE).

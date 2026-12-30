# Terra Pilot

Self-contained Windows chat assistant for live Terraria and tModLoader worlds. It bundles the compiled `TerraMcpBridge.tmod`, installs and enables it in one click, and connects your choice of local or cloud LLM directly to safe, assistant-only world tools.

## Features

- **One-click mod install:** Installs and enables the bundled `TerraMcpBridge.tmod` inside your tModLoader `Mods` folder.
- **Find biomes and chests:** Locate vanilla and Calamity biomes (Shimmer, Sunken Sea, Abyss, Dungeon, Jungle Temple, and more) or search all chests for an item, with instant Teleport buttons.
- **Live player helpers:** Check state/inventory, give or remove items, teleport to landmarks or coordinates, look up recipes, heal, adjust time/weather, or spawn NPCs.
- **Safe structure building:** Build arenas, skybridges, hellevators, or NPC houses with one-click Undo. Arenas check for overlapping man-made structures first and pause for confirmation before building.
- **Scoped by design:** No boss combat AI, no player movement/dodging automation, and no offline `.wld` or `.plr` file editing.
- **Pluggable LLM:** Works with any OpenAI-compatible tool-calling endpoint, with one-click presets for local Ollama (`qwen2.5:3b`) and OpenRouter (`openrouter/free`).

## Quick Start

1. Download and run the **Terra Pilot** Windows installer (`.exe`).
   - Windows SmartScreen may warn because the installer is unsigned. Click **More info** -> **Run anyway**.
2. Open Terra Pilot and click **Install Mod**.
3. Launch **tModLoader**, reload mods if needed, and load a world. The top status pill will turn green and show your world name.
4. Click **Settings** to pick an LLM:
   - **Ollama Local (free, offline):** Install [Ollama](https://ollama.com/), run `ollama pull qwen2.5:3b`, and use the **Ollama Local** preset (`http://127.0.0.1:11434/v1`).
   - **OpenRouter Free (cloud):** Click **OpenRouter Free** (`https://openrouter.ai/api/v1`, model `openrouter/free`) and paste your API key.
5. Click **Test Connection**, save, and start chatting.

## Safety Note

Terra Pilot runs all bridge requests strictly over `http://127.0.0.1` using the session token written by `TerraMcpBridge` at `%LOCALAPPDATA%\terra-mcp\bridge.json`. LLM tool calls cannot bypass the arena overlap confirmation gate; only clicking **Build anyway** in the app sends `confirm: true`.

## Development

Prerequisites: Node.js 20+, Rust stable toolchain, and Windows WebView2/MSVC build tools (for desktop bundling).

```bash
npm install
npm run build
cargo test --manifest-path src-tauri/Cargo.toml
npx tauri build
```

The NSIS installer outputs to `src-tauri/target/release/bundle/nsis/`.

## License

MIT. See [LICENSE](LICENSE).

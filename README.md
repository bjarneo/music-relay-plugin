# Relay

Relay is a WebAssembly visualizer for Listening mode in Music.
A broadcast tower stands above a city at night.
Each beat flashes the beacon and sends a radio ring across the clouds.
The bass lights the clouds from the inside, and the mids light the tower from its base like a level meter.
The treble makes the windows of the city twinkle, and each track gets its own skyline and clouds.

[![A red broadcast tower in front of a lit cloud, with radio rings across the sky](preview.png)](preview.mp4)

[Watch the 6-second preview](preview.mp4)

The plugin uses the colors of your Omarchy theme. The preview uses the Tokyo Night theme.

## Install

1. From the root of this repository, install the plugin.

   ```sh
   install -Dm644 relay.wasm ~/.config/music/visualizers/relay.wasm
   ```

2. In Music, open **Settings → Visualizer**.
3. In the **Plugins** row, select **Reload**.
4. Select **Relay**.

In a window narrower than 900 points, the plugin hides the cover and puts the other parts in 1 column below the tower.

## Build from source

The build needs Rust, the `wasm32-unknown-unknown` target, and the Music SDK at `../Music/plugins/sdk`.
The prebuilt plugin needs none of these tools.

```sh
cargo test --locked
cargo build --locked --release --target wasm32-unknown-unknown
cp target/wasm32-unknown-unknown/release/relay.wasm relay.wasm
cargo run -q --manifest-path ../Music/Cargo.toml -p music-plugin --example check -- relay.wasm
```

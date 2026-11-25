# zellij-flow

One key, one purpose: jump to a tab (and a pane in it) for a task, creating it the first time.

`zellij-flow` is a background [Zellij](https://zellij.dev) 0.46 plugin. A keybinding sends it a small JSON message
such as "go to the `VCS` tab, pane `lazygit`, running `lazygit`". The plugin then:

1. **Creates the tab** if it does not exist, with your command running in it (plus a compact bar at the bottom).
2. **Switches to the tab** if it exists and you did not ask for a specific pane.
3. **Focuses the pane** if a pane with that name already exists in the tab.
4. **Stacks a new pane** running your command in the tab otherwise.

New tabs and panes start in the working directory of the pane you were in.

## Install

Requires Zellij 0.46. Choose **one** of the two options, then continue with [Configure](#configure).

### Option A: use the packaged plugin (no build)

Nothing to install. Zellij downloads and caches the latest release from this location:

```
https://github.com/moskitohero/zellij-flow/releases/latest/download/zellij-flow.wasm
```

### Option B: build it yourself

You need Rust 1.95 or newer and the WASM target:

```sh
rustup target add wasm32-wasip1
cargo build --release --target wasm32-wasip1
```

The plugin is then at this location, with the absolute path to your checkout:

```
file:/absolute/path/to/zellij-flow/target/wasm32-wasip1/release/zellij-flow.wasm
```

## Configure

In `config.kdl`, declare an alias, load the plugin in the background and bind keys. Use the location from
option A or B as `location`:

```kdl
plugins {
    // Option A (packaged plugin). For option B, use the file: location instead.
    flow location="https://github.com/moskitohero/zellij-flow/releases/latest/download/zellij-flow.wasm"
}

load_plugins {
    flow
}

keybinds {
    shared_except "locked" {
        bind "Alt g" {
            MessagePlugin "flow" {
                name "focus"
                payload "{\"tab\":\"VCS\",\"pane\":\"lazygit\",\"command\":[\"lazygit\"]}"
            }
        }
        bind "Alt a" {
            MessagePlugin "flow" {
                name "focus"
                payload "{\"tab\":\"AI\",\"pane\":\"claude\",\"command\":[\"claude\"]}"
            }
        }
    }
}
```

On first load, Zellij asks you to grant the plugin its permissions (read and change application state,
run commands, run actions). Accept them, or the plugin does nothing.

Press `Alt g`: the `VCS` tab appears with lazygit. Press `Alt a`: the `AI` tab appears with Claude. Press `Alt g`
again from anywhere: you are back in lazygit.

## Message reference

The message name is always `focus`. The payload is a JSON object:

| Field     | Type     | Default    | Description                                                    |
|-----------|----------|------------|----------------------------------------------------------------|
| `tab`     | string   | required   | Tab name.                                                      |
| `pane`    | string   | = `tab`    | Pane name, matched against terminal pane titles in that tab.   |
| `command` | string[] | required   | Program and arguments. Run directly, not through a shell.      |
| `new`     | bool     | `false`    | Always open a new stacked pane instead of reusing a pane.      |
| `hold`    | bool     | `false`    | Keep the pane open after the command exits.                    |

Unknown fields, empty names and control characters are rejected, and an error pane explains what was wrong.

More recipes (several panes in one tab, shell commands, always-new panes) are in [docs/examples.md](docs/examples.md).
How the decision works in detail is in [docs/behavior.md](docs/behavior.md).

## Development

```sh
cargo test
cargo build --release --target wasm32-wasip1
```

## License

MIT

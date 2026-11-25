# Examples

All snippets are the `payload` of a `MessagePlugin "flow"` binding (see the README for the surrounding KDL).
Inside KDL strings, escape quotes as `\"`.

## One tab, one tool

```json
{"tab":"VCS","pane":"lazygit","command":["lazygit"]}
```

First press creates the `VCS` tab running lazygit. Later presses return to it.

## Several tools in one tab

```json
{"tab":"VCS","pane":"lazygit","command":["lazygit"]}
{"tab":"VCS","pane":"jjui","command":["jjui"]}
```

Both live in the `VCS` tab as stacked panes. Each key focuses its own pane, creating it on first use.

## Pane name defaults to the tab name

```json
{"tab":"Logs","command":["tail","-f","/var/log/system.log"]}
```

## Use a shell for pipes, aliases or scripts

`command` is not run through a shell. Wrap it yourself:

```json
{"tab":"Dev","pane":"server","command":["sh","-c","npm run dev"]}
{"tab":"VCS","pane":"lazygit","command":["nu","-c","lazygit"]}
```

## Keep the output after a command exits

```json
{"tab":"Build","pane":"tests","hold":true,"command":["cargo","test"]}
```

## Always open a fresh pane

```json
{"tab":"Scratch","new":true,"command":["zsh"]}
```

Every press adds a new stacked pane to the `Scratch` tab.

## Troubleshooting

- **Nothing happens:** permissions were denied or never answered. Remove the cached grant (Zellij stores it in its
  `permissions.kdl` cache) and reload the plugin.
- **Plugin not found:** the `location` in `plugins { flow location=... }` must be a reachable `https://` URL, or an
  absolute `file:` path to an existing `.wasm`.
- **"tab has no tiled terminal pane to stack under":** the tab only holds floating or plugin panes. Open a terminal
  pane in it first.
- **"pane creation did not complete":** Zellij did not create the pane within 2 seconds. Check that the command exists.

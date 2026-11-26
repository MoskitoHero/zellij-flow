# Behavior

## Decision

For each `focus` message the plugin looks at the current tabs and panes:

| Situation                                                        | Action                                              |
|------------------------------------------------------------------|-----------------------------------------------------|
| No tab named `tab`                                               | Create the tab, running `command` in the first pane |
| Tab exists, `new` is false, no `pane` given                      | Go to the tab                                       |
| Tab exists, `new` is false, a terminal pane titled `pane` exists | Focus it (this also brings it above floating panes)    |
| Otherwise                                                        | Run `command` in a new pane stacked in that tab     |

The new pane is stacked under the focused tiled terminal pane, or the first tiled terminal pane if none is focused.
Floating, suppressed and plugin panes are never used as stacking targets. Floating and plugin panes are never matched by name; suppressed panes are, because stack-list mode hides the other members of a stack that way.

## Working directory

The working directory of the pane that has focus when the key is pressed is used for the new tab or pane.

## Queueing

- Messages that arrive before permissions are granted, or before the first tab and pane update, are queued and applied
  once Zellij reports its state.
- While a tab or pane is being created, further messages wait until Zellij confirms the creation, or 2 seconds pass.

## Errors

Invalid payloads and failed creations open a small command pane that prints `flow: <reason>` and waits for Enter.
The same message goes to the plugin's stderr. If permissions are denied, messages are dropped.

## Zellij 0.46 specifics

- The plugin is pinned to `zellij-tile = "=0.46.0"`.
- A new tab is created from a layout built as JSON, because `zellij-tile` does not expose its layout types.
- Stacked panes are created with a blocking new-pane action, because the dedicated stacked-pane action loses its
  command and name in the 0.46 plugin protocol.

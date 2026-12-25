# AI agent link and scripts

An AI agent (Claude Code, or anything that speaks MCP) can look at the open artwork and work on it.
The app never opens a port: with **AI agent** turned on it calls out to a small helper on the user's
computer, `tools/agent/procraft_agent.py`, which the agent also talks to.

    Claude  --MCP over stdio-->  procraft_agent.py  <--HTTP, the app calls out--  ProCraft

## Safety

- Off by default, and off again each time the app starts.
- A pairing code (made by the helper, kept in `~/.procraft-agent/code`) goes with every call.
- The helper listens on 127.0.0.1 unless started with `--lan`.
- A script has only the commands below: no files, no network, no settings.
- Each script is one step of undo.

## Between the app and the helper (HTTP, port 8765, JSON bodies)

Every call has the header `X-ProCraft-Code: <code>`. A wrong or missing one is answered 403,
and after five wrong ones that device is answered 429 for 30 seconds.

- `POST /app/next`, body `{"app":"ProCraft","version":1,"artwork":true,"first":false}` (`artwork`:
  whether one is open; `first`: the app has just connected, answered 204 at once). Held up to 20 s. 200 `{"id":"<text>","name":"<text>","script":{...}}`, or 204 for nothing yet.
- `POST /app/answer`, body `{"id":"<same>","answer":{...}}` (what the script gave). 200 `{}`.

## A script

    {"name": "Night sky", "steps": [
      {"do": "add_layer", "name": "Sky", "as": "sky"},
      {"do": "rect", "layer": "sky", "x": 0, "y": 0, "w": 512, "h": 300, "colour": "#1a1c4c"},
      {"do": "look", "max": 1024}
    ]}

`layer` is an id from `info`, a name given with `as` earlier in the script, or left out for the
current layer. Colours are `#rrggbb` or `#rrggbbaa`. Pixels count from the top left. At most 500 steps.

| do | fields | gives |
|---|---|---|
| `info` | | `width`, `height`, `pixel_art`, `current`, `layers` (bottom first: `id`, `name`, `visible`, `opacity`, `locked`, `kind`) |
| `look` | `layer` (left out: the whole picture), `max` (longest side, 1024) | `png` (base64), `width`, `height`, `scale` |
| `add_layer` | `name`, `as` | `id` |
| `select_layer` | `layer` | |
| `name_layer` | `layer`, `name` | |
| `opacity` | `layer`, `value` 0-1 | |
| `visible` | `layer`, `on` | |
| `duplicate_layer` | `layer`, `name`, `as` | `id` |
| `clear` | `layer` | |
| `rect` | `layer`, `x`, `y`, `w`, `h`, `colour`, `radius` | |
| `ellipse` | `layer`, `x`, `y`, `w`, `h`, `colour` | |
| `line` | `layer`, `points` [[x,y],...], `width`, `colour`, `closed` | |
| `polygon` | `layer`, `points`, `colour` | |
| `gradient` | `layer`, `x`, `y`, `w`, `h`, `from`, `to`, `angle` (0 left to right, 90 down) | |
| `pixels` | `layer`, `x`, `y`, `rows` (texts, one letter a pixel), `palette` {letter: colour}; `.` leaves the pixel | |
| `replace_colour` | `layer`, `from`, `to`, `tolerance` 0-255 | `changed` |
| `outline` | `layer`, `width`, `colour` | |
| `shadow` | `layer`, `dx`, `dy`, `colour` | |
| `flip` | `layer`, `across` true for left-right | |
| `move` | `layer`, `dx`, `dy` | |

The answer: `{"ok": true, "results": [{...one a step...}]}`. On a step that fails:
`{"ok": false, "error": "step 3 (rect): plain words", "results": [...those before it...]}`; the whole
script is then taken back, so a failed script changes nothing.

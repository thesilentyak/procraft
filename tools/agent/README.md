# Let Claude work in ProCraft

`procraft_agent.py` is a small helper that runs on your computer and links Claude Code to the ProCraft
app. With it you can say "add a night sky behind my character" and Claude looks at your open artwork,
draws on it and checks the result. ProCraft can be on the same computer, or on a phone or tablet.

You need Python 3.10 or newer. There is nothing else to install.

## Set it up once

In a terminal, with the real path to this folder in place of `<path>`:

    claude mcp add procraft -- python <path>/procraft_agent.py --lan

If the path has spaces, put it in quotes. `--lan` lets a phone or tablet connect; leave it out if
ProCraft runs on this same computer.

From then on Claude Code starts the helper by itself. The first time, Windows may ask whether Python can
use the network: allow it on **private** networks only.

## Connect the app

1. Start Claude Code and ask it: "Is ProCraft connected?" It gives you an address and a code of six letters and numbers.
2. Open an artwork in ProCraft.
3. Open **Generate**, tap the server's name at the top right, and scroll down to **AI agent**. Type the
   address and the code, and turn on **Let it work here**.
4. Ask Claude for something: "Look at my drawing and add a soft shadow under the cat."

A phone has to be on the same network as the computer, or both have to be on Tailscale. If you're given
two addresses, use the Tailscale one when you're away from home. AI agent turns itself off each time the
app starts, so turn it on again when you want it. Connect one device at a time.

To see the address and code without Claude: `python procraft_agent.py serve --lan`.

## What Claude can and can't do

It can:

- see the open artwork and its layers;
- add, copy, name, show, hide, empty and move layers;
- draw shapes, lines, gradients and single pixels, change colours, and add outlines and shadows.

Everything one script does is one step of undo, so one tap on Undo takes it back.

It can't, through this helper, open your other artworks, read files on your phone, change the app's
settings or go online. The app only knows the drawing commands listed in `docs/agent.md`.

The pictures Claude looks at are sent to Claude, like anything else you show it. Don't connect it to an
artwork you want to keep to yourself.

## Turn it off

- **For now:** turn AI agent off in ProCraft, or close the app.
- **For good:** `claude mcp remove procraft`
- **If someone else has seen your code:** `python procraft_agent.py new-code`. The old one stops working
  at once, and you type the new one in the app.

The code and the pictures travel over your network without encryption. That is fine at home. On a network
you don't trust, use the Tailscale address, which is encrypted.

## If it doesn't connect

- **The app can't reach the address:** check that both are on the same network and that Windows Firewall
  lets Python through on private networks.
- **"Only for ProCraft on this same computer":** the helper was started without `--lan`. Remove it with
  `claude mcp remove procraft`, add it again with the line above, and close other Claude windows.
- **Wrong code:** after five wrong tries the helper refuses that device for 30 seconds. Wait, then type
  it again.
- **Another program is using the port:** add `--port 8766` to the end of the line above, and type the
  address with that number.

Several Claude windows can be open at once; they share one connection to the app.

## Try it without Claude

`examples/` has three small scripts. This sends one to the open artwork and saves the picture it takes
beside the file:

    python procraft_agent.py run examples/night-landscape.json --lan

- `night-landscape.json`: a night sky with hills and a house, for a canvas about 1024 pixels wide.
- `pixel-heart.json`: a 16 by 16 pixel-art heart, for a small pixel-art canvas.
- `recolour-outline-shadow.json`: on the current layer, turns the heart's red to blue, then adds an
  outline and a shadow. Run it after the heart.

## For developers

The contract is `docs/agent.md`. Run the tests with `python -m unittest` in this folder.

<h1 align="center"><img src="docs/images/icon.png" alt="" width="54" height="54"> Cozy Nook</h1>

<p align="center"><strong>A free, open-source 2D and 3D home planner for Windows and Linux.</strong><br>
Draw to scale, try out real furniture models and see how the light falls in each room.</p>

<p align="center">
  <a href="https://github.com/giodec2/Cozy-Nook/releases/download/v1.0.1/cozy-nook-1.0.1-windows-x86_64.zip"><strong>Download for Windows</strong></a> &nbsp; · &nbsp;
  <a href="https://github.com/giodec2/Cozy-Nook/releases/download/v1.0.1/cozy-nook-1.0.1-linux-x86_64.tar.gz"><strong>Download for Linux</strong></a> &nbsp; · &nbsp;
  <a href="https://github.com/giodec2/Cozy-Nook/releases/tag/v1.0.1">1.0.1 release notes</a>
</p>

<p align="center">
  <a href="https://rustyard.store/apps/cozy-nook/"><img src="https://rustyard.store/badge.svg" alt="Listed on Rustyard"></a>
</p>

[![Sunlit lounge in Juniper House, with an oak chair, a cream sofa and a herringbone floor. Download the 30-second film.](docs/images/juniper-lounge.webp)](https://github.com/giodec2/Cozy-Nook/releases/download/v1.0.1/Cozy-Nook-1.0.mp4)

<p align="center">
  <a href="https://github.com/giodec2/Cozy-Nook/releases/download/v1.0.1/Cozy-Nook-1.0.mp4"><strong>▶ Get the 30-second film</strong> (MP4)</a> &nbsp; · &nbsp;
  <a href="https://github.com/giodec2/Cozy-Nook/releases/download/v1.0.1/Juniper-House.nookbundle">Open this house in Cozy Nook</a> &nbsp; · &nbsp;
  <a href="examples/Juniper-House.pdf">See both floor plans</a>
</p>

I wanted to plan my own home. I kept hitting paywalls for things as ordinary as choosing a chair. So I built Cozy Nook in Rust and made it free for everyone.

**No account. No subscriptions. No locked furniture.** Your projects live on your computer. The editor and starter homes work offline. Download extra models once, then use them offline too.

## Try it in five minutes

Extract the download for your system and run `cozy-nook.exe` on Windows or `./cozy-nook` on Linux. Both downloads are for x86-64. You can start designing without installing Blender or connecting an AI assistant.

1. **Open Linden House.** In 2D, drag the wall between the living room and study. Watch both room areas change. Press **Ctrl+Z** to put it back.
2. **Go upstairs.** Click **UP** on the stairs. Switch to **3D → Saved views → Upstairs**. Select the bed, choose **Paint surface** and try another fabric.
3. **See the whole house.** Choose **House**, drag with the left mouse button to orbit and the right to pan. Change **Sky & lighting** from **Day** to **Golden**. Save your version with **Ctrl+S**.

![A plan taking shape in the Cozy Nook editor, followed by a furnished 3D view](docs/images/cozy-nook-in-action.webp)

[2D screenshot](docs/images/juniper-plan.webp) · [3D screenshot](docs/images/juniper-3d.webp) · [User guide and shortcuts](docs/GUIDE.md) · [Build from source](#run-locally) · [Connect an assistant](docs/MCP.md) · [Report a bug](https://github.com/giodec2/Cozy-Nook/issues)

## From a floor plan to a furnished home

| What you want to try | How to do it |
| --- | --- |
| Recreate your apartment | Trace a PNG or JPEG using a known distance, or draw rooms and type their inside dimensions. Joined walls move together. |
| Check whether a sofa fits | Set its exact width, depth and height. Snap to a wall with a gap, rotate it or nudge it by 1 cm. Flip a door to check its swing. |
| Compare two layouts | Duplicate a furnished floor, move rooms with their contents and try different partitions. Add straight stairs, floor openings and a roof. |
| Personalise a room | Paint opposite sides of a wall independently. Try wood, tile or fabric, adjust sheen and recolour supported model surfaces. |
| Plan the garden | Draw a path, fence, hedge, pool or patio. Place trees and add a balcony upstairs. |
| Share a design | Export a dimensioned PDF with one sheet per floor or a portable `.nookbundle` with the extra models. Local projects retain up to eight previous saves. |

### Furniture you can keep

The desktop app starts with **44 entries**, including 30 Scopia models, 12 original pieces, stairs and a floor opening. **Furnish → Add packages…** lets you preview and add one piece or an entire collection.

- **Scopia** includes 500 models from the Sweet Home 3D library, including the 30 already bundled. Look under **Build** for doors and windows.
- **Poly Haven** adds 167 models including chairs, lamps, plants and kitchenware.
- **Your own files** can be imported from self-contained static GLB models and OBJ-based Sweet Home 3D furniture libraries (`.sh3f`).

With both packages installed, the catalogue has **681 distinct entries**. [Package details and credits](assets/packages/README.md) · [Import and material support](docs/GUIDE.md#furniture-lighting-and-rendering)

## Explore Juniper House

![Juniper House seen from the garden, with its balcony, swimming pool and patio](docs/images/juniper-garden.webp)

The lounge at the top and the exterior above are two **Cozy Nook renders of the same editable project**. Juniper House has nine rooms across two floors, about 206 m² of floor space and 21 additional models packed with the plan.

[Download Juniper House](https://github.com/giodec2/Cozy-Nook/releases/download/v1.0.1/Juniper-House.nookbundle), choose **Import project** and open the bundle. Under **Saved views**, switch between **Lounge** and **Garden**. Move the oak chair closer to the window or change the brick finish and compare the results.

The live 3D view uses Bevy. To make a photo, install [Blender](https://www.blender.org/download/) 4.2 or newer and click **Render**. Cycles runs locally, with a CPU fallback when a supported GPU is unavailable. [Rendering and camera controls](docs/GUIDE.md#furniture-lighting-and-rendering)

## Optional AI control with MCP

Cozy Nook includes a local Model Context Protocol server. An assistant can inspect a plan, find installed furniture across floors, edit rooms, position cameras and start a render on request. Edits can be previewed, and a whole batch takes one Undo step.

Open **File → AI connection**. Choose **Read only** for a review or **Edit, save & render** to allow changes. Enable MCP and copy the configuration into a trusted local client. The connection starts off. Your client may send information it reads to its model provider.

Try this with Juniper House open in editing mode.

> Find the oak lounge chair downstairs. Tell me how wide it is, select it, then show me the room from eye level. Leave the furniture where it is.

The [Juniper House example](examples/mcp_house.py) builds the house from a blank project using scripted MCP calls. It uses the models you have installed. With the base catalogue alone it substitutes or omits some furnishings. [Setup, prompts and all 23 tools](docs/MCP.md)

## Run locally

Use a current stable Rust toolchain. On Linux, install a C toolchain, CMake, `pkg-config`, the Wayland and X11 development libraries and a Vulkan driver. Desktop file dialogs use the XDG portal.

<details>
<summary>Linux build dependencies</summary>

**Fedora**

```sh
sudo dnf install gcc cmake pkgconf-pkg-config wayland-devel libxkbcommon-devel libX11-devel libXi-devel mesa-vulkan-drivers
```

**Debian or Ubuntu**

```sh
sudo apt install build-essential cmake pkg-config libwayland-dev libxkbcommon-dev libx11-dev libxi-dev mesa-vulkan-drivers
```

</details>

```sh
git clone https://github.com/giodec2/Cozy-Nook.git
cd Cozy-Nook
cargo run --release --locked
```

To open the example directly, run `cargo run --release --locked -- examples/Juniper-House.nookbundle`. Run the test suite with `cargo test --release --locked`. [Verification and opt-in tests](docs/EVALUATION.md)

## Contribute

If something feels awkward, [open an issue](https://github.com/giodec2/Cozy-Nook/issues/new) with your operating system, the steps you took and what you expected. A screenshot or a small example plan helps. Remove private floor plans and embedded reference images before sharing.

Cozy Nook supports straight walls and stairs and one automatic roof style per building. Use it for planning and visualisation. Have construction drawings, structural work and code compliance checked by a qualified professional. Keep a separate copy of older projects before saving them in the new format.

## Licence and credits

The application is [AGPL-3.0-or-later](LICENSE). Scopia Visual Interfaces Systems supplied the [Scopia furniture](assets/scopia/ATTRIBUTION.md) under [CC BY 3.0](assets/scopia/LICENSE.txt). Poly Haven artists supplied [models](assets/packages/README.md) and [surface textures](assets/finishes/CREDITS.md) under CC0. [DM Sans](assets/fonts/DM-Sans-OFL.txt) and [Instrument Serif](assets/fonts/Instrument-Serif-OFL.txt) use the SIL Open Font License. [Catalogue artwork](assets/catalog/ARTWORK.md) · [Film and example credits](docs/MEDIA.md)

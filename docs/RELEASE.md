**Cozy Nook 1.0.1 is a free, open-source home planner for Windows and Linux.** Draw a floor plan, furnish it, walk through it in 3D and keep the project on your computer. No subscription or account required.

[Windows x86-64 · ZIP](https://github.com/giodec2/Cozy-Nook/releases/download/v1.0.1/cozy-nook-1.0.1-windows-x86_64.zip) · [Linux x86-64 · tar.gz](https://github.com/giodec2/Cozy-Nook/releases/download/v1.0.1/cozy-nook-1.0.1-linux-x86_64.tar.gz) · [30-second film · MP4](https://github.com/giodec2/Cozy-Nook/releases/download/v1.0.1/Cozy-Nook-1.0.mp4)

![Juniper House, rendered in Cozy Nook](https://raw.githubusercontent.com/giodec2/Cozy-Nook/v1.0.1/docs/images/juniper-lounge.webp)

### Changes in 1.0.1

- The new Reading Nook icon appears in Projects and the editor.
- Updated ZIP and JSON handling and switched Bevy's texture decompression backend. The project format is unchanged.
- Added integrity checks for cached Scopia models and tighter checks on gallery paths and the local MCP session.
- Blender discovery now skips relative search paths. If you set `COZY_NOOK_BLENDER`, use the absolute path to the executable.

### Try the house in the film

Extract the archive for your system and open `cozy-nook.exe` on Windows or run `./cozy-nook` on Linux. Try **Linden House** immediately, or download [Juniper House](https://github.com/giodec2/Cozy-Nook/releases/download/v1.0.1/Juniper-House.nookbundle) and choose **Import project**. Its 21 extra models come with it. Switch between **Lounge** and **Garden** in Saved views. [View both floor plans](https://github.com/giodec2/Cozy-Nook/releases/download/v1.0.1/Juniper-House.pdf)

### What you can do in 1.0

- Trace a reference image, set exact room dimensions, move connected walls and align furniture.
- Build multiple storeys with stairs, floor openings, roofs, balconies and gardens.
- Browse 44 offline entries or install the Scopia and Poly Haven packages for a total of 681 distinct catalogue entries. Import your own GLB and supported SH3F libraries.
- Change finishes and lighting, save viewpoints and render photos locally with optional Blender Cycles.
- Export a PDF per project with a sheet for each floor, share a portable bundle and recover earlier saves.
- Connect a local MCP client for inspection or editing. Access starts off. The included example builds Juniper House with scripted tool calls.

### Before upgrading

Keep an untouched copy of important plans. Version 1.0 reads project formats 1–6. Earlier versions may not open plans saved with new features. Interactive graphics and Cycles rendering have been checked on Linux. Windows desktop graphics still need hands-on testing. The editor supports straight stairs and walls and one roof style per building.

[User guide](https://github.com/giodec2/Cozy-Nook/blob/v1.0.1/docs/GUIDE.md) · [MCP setup](https://github.com/giodec2/Cozy-Nook/blob/v1.0.1/docs/MCP.md) · [Film and furniture credits](https://github.com/giodec2/Cozy-Nook/blob/v1.0.1/docs/MEDIA.md) · [Report an issue](https://github.com/giodec2/Cozy-Nook/issues/new)

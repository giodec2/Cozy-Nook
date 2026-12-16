# /// script
# requires-python = ">=3.11"
# dependencies = ["mcp>=1.20,<2"]
# ///
"""Build Juniper House from an empty project using only Cozy Nook's MCP tools."""

import argparse
import asyncio
import math
import os
from pathlib import Path

from mcp.client.stdio import stdio_client

from mcp import ClientSession, StdioServerParameters


def room(name, a, b):
    return {"op": "add_room", "name": name, "a": a, "b": b}


def paint(target, slot, texture, color=None):
    return {
        "op": "paint",
        "target": target,
        "slot": slot,
        "finish": {"texture": texture, "color": color},
    }


def outside(kind, start, end):
    return {"op": "add_site", "kind": kind, "a": start, "b": end}


def opening(walls, point, kind, **settings):
    """Use the host actually returned by inspect_floor, including shared spans."""
    for wall in walls:
        a, b = wall["a"], wall["b"]
        offset = math.dist(a, point)
        if abs(offset + math.dist(b, point) - wall["length"]) < 1e-6:
            return dict(op="add_opening", wall=wall["id"], offset=offset, kind=kind, **settings)
    raise ValueError(f"No host wall at {point}")


async def build(session, args):
    async def call(tool, **params):
        result = await session.call_tool(tool, params)
        if result.isError:
            raise RuntimeError(f"{tool} failed. {result.content[0].text}")
        return result.structuredContent

    state = await call("get_state")
    for _ in range(300):
        if not state["catalogue_loading"]:
            break
        await asyncio.sleep(0.2)
        state = await call("get_state")
    if state["catalogue_loading"]:
        raise RuntimeError("Waiting for the local catalogue timed out.")
    if state["project"] and state["project"]["dirty"]:
        raise RuntimeError("Save your current project before trying this example.")

    assets = set()
    offset = 0
    while offset is not None:
        page = await call("search_catalog", limit=50, offset=offset)
        assets.update(i["asset"] for i in page["items"])
        offset = page["next_offset"]
    print(f"Found {len(assets)} installed models")
    state = await call("new_project", name="Juniper House")
    revision = state["revision"]

    async def edit(*ops):
        nonlocal revision
        result = await call(
            "apply_edits", operations=[op for op in ops if op], expected_revision=revision
        )
        revision = result["revision"]
        return [r["result"] for r in result["results"]]

    def place(asset, x, y, rotation=0, fallback=None, **settings):
        if asset not in assets:
            if not fallback:
                return None  # optional library fixture
            asset = fallback
        return dict(op="place", asset=asset, position=[x, y], rotation=rotation, **settings)

    # Tile rooms on common wall centrelines. The two levels have different partitions.
    await edit(
        room("Living & kitchen", [0, 0], [7.2, 8.5]),
        room("Entry", [7.2, 0], [10, 8.5]),
        room("Washroom", [10, 0], [13.2, 3]),
        room("Studio", [10, 3], [13.2, 8.5]),
        {"op": "environment", "time_of_day": 10.0, "sun_azimuth": 163, "ground": "Grass"},
    )
    for floor in range(2):
        if floor:
            await edit(
                {"op": "add_floor", "name": "Bedrooms"},
                room("Guest bedroom", [0, 0], [7.2, 4.2]),
                room("Main bedroom", [0, 4.2], [7.2, 8.5]),
                room("Landing", [7.2, 0], [10, 8.5]),
                room("Bathroom", [10, 0], [13.2, 3.75]),
                room("Bedroom", [10, 3.75], [13.2, 8.5]),
            )
        plan = await call("inspect_floor")
        walls = plan["walls"]

        def door(x, y, asset=None, walls=walls, **kw):
            return opening(walls, [x, y], "Door", asset=asset if asset in assets else None, **kw)

        def window(x, y, width, sill=0.6, height=1.6, walls=walls):
            return opening(walls, [x, y], "Window", width=width, sill=sill, height=height)

        finishes = []
        for r in plan["rooms"]:
            tile = r["name"] in ("Bathroom", "Washroom")
            finishes.append(
                paint(r["target"], "floor", "terrazzo_tiles" if tile else "herringbone_parquet")
            )
        for w in walls:
            if w["a"][0] == w["b"][0] == 13.2 or w["a"][1] == w["b"][1] == 8.5:
                finishes.append(paint(w["target"], "side-b", "smooth_paint", [233, 225, 209]))
        await edit(
            door(7.2, 6.95, angle=30),
            door(7.2, 1.65, angle=30),
            door(10, 1.13, angle=35),
            door(10, 6.9, angle=35),
            window(2.15, 0, 2.45, 1.0, 1.3),
            window(5.58, 0, 1.95),
            window(0, 1.93, 1.95),
            window(0, 6.7, 1.68),
            window(8.65, 0, 1.34),
            window(11.45, 0, 1.36, 1.56, 0.68),
            window(13.2, 5.2, 1.42),
            window(11.6, 8.5, 1.96),
            window(2.15, 8.5, 3.0, 0.28, 2.04),
            door(5.65, 8.5, "scopia:219", angle=0),
            window(8.55, 8.5, 1.45) if floor else door(8.48, 8.5, "scopia:218", angle=0),
            *finishes,
        )

    await edit(
        place("scopia:3", 3.32, 5.49),
        place("wardrobe", 6.34, 4.62),
        place("haven:side_table_01", 2.04, 4.63, fallback="coffee-table", width=0.52, depth=0.46),
        place("scopia:55", 2.04, 4.63, elevation=0.56 if "haven:side_table_01" in assets else 0.4),
        place("scopia:157", 0.54, 7.91),
        place("scopia:24", 0.82, 5.2, -54),
        place("scopia:4", 2.15, 2.97, 180),
        place("scopia:87", 0.6, 3.6),
        place("wardrobe", 6.25, 3.73, 180),
        place("scopia:82", 5.47, 0.55),
        place("chair", 5.47, 1.29, 180),
        place("bed", 11.46, 5.12),
        place("scopia:87", 12.66, 4.3),
        place("scopia:80", 11.61, 3.21, 180),
        place("scopia:492", 12.54, 1.02),
        place("scopia:479", 11.45, 0.59),
        outside("Balcony", [0.15, 8.58], [7.05, 10.3]),
        place("scopia:384", 1.05, 9.36, -75),
        place("scopia:384", 3.15, 9.36, 75),
        {"op": "roof", "kind": "Hip", "pitch": 26, "overhang": 0.44},
        {"op": "use_floor", "floor": 0},
    )

    placed = await edit(
        place("stairs", 9.23, 4.14, depth=3.85),
        place("scopia:75", 0.72, 4.76, -90),
        place("rug", 2.36, 4.78, 90, width=3.25, depth=2.35),
        place(
            "haven:modern_coffee_table_01",
            2.34,
            4.77,
            0 if "haven:modern_coffee_table_01" in assets else 90,
            fallback="scopia:177",
        ),
        place("haven:modern_arm_chair_01", 2.88, 6.95, 144, fallback="scopia:24"),
        place("haven:potted_plant_01", 0.7, 7.66, fallback="scopia:157"),
        place("scopia:87", 0.55, 3.11),
        place("haven:wall_clock", 0.12, 4.7, -90, elevation=1.56, width=0.55, height=0.55),
        place(
            "haven:potted_plant_04",
            2.3,
            5.04,
            elevation=0.40 if "haven:modern_coffee_table_01" in assets else 0.49,
        ),
        place("scopia:78", 5.03, 5.42, 90, width=2.65),
        place("scopia:157", 4.99, 7.27),
        place("dining-table", 4.8, 2.25),
        *[
            place("chair", x, y, angle)
            for x in (4.38, 5.22)
            for y, angle in ((1.45, 0), (3.05, 180))
        ],
        place("scopia:355", 4.8, 2.25, elevation=0.755),
        place("haven:modern_ceiling_lamp_01", 4.8, 2.25, elevation=1.78, height=0.9),
        place(
            "haven:modern_wooden_cabinet",
            1.48,
            0.47,
            fallback="desk",
            width=2.5,
            depth=0.65,
            height=0.89,
            name="Kitchen worktop",
        ),
        place("scopia:337", 1.15, 0.48, elevation=0.89, height=0.18, depth=0.52),
        place("scopia:102", 2.31, 0.45, elevation=0.89),
        place("haven:electric_stove", 3.05, 0.49),
        place("scopia:466", 3.65, 0.48),
        place("scopia:73", 11.04, 2.55, 180),
        place("scopia:479", 12.57, 0.66),
        place("scopia:84", 11.43, 3.55),
        place("chair", 11.43, 4.34, 180),
        place("scopia:48", 11.08, 3.48, elevation=0.75),
        place("scopia:69", 12.39, 7.69, 130),
        place("bookcase", 12.83, 6.84, 90),
        place("scopia:36", 10.62, 7.91),
        outside("Patio", [0, 8.58], [7.2, 11.1]),
        outside("Driveway", [7.45, 8.58], [9.56, 13.2]),
        outside("Pool", [-4.6, 0.7], [-1.12, 8.3]),
        outside("Garden", [10, 8.79], [13.45, 9.61]),
        outside("Garden", [-4.6, 8.72], [-1.12, 9.52]),
        outside("Hedge", [-5.7, -1.96], [-5.7, 11.62]),
        outside("Fence", [-5.7, -2.02], [15.52, -2.02]),
        outside("Fence", [15.52, -2.02], [15.52, 11.5]),
        outside("Tree", [13.53, 6.14], [15.45, 8.06]),
        outside("Tree", [13.52, -0.65], [15.45, 1.28]),
        outside("Tree", [-5.1, 10.05], [-2.7, 12.45]),
        outside("Tree", [-4.6, -1.65], [-2.7, 0.25]),
        outside("Garden", [0.12, 11.23], [4.67, 11.78]),
        outside("Hedge", [10.26, 12.2], [15.34, 12.2]),
        place("scopia:385", 2.4, 9.31),
        place("scopia:386", 2.4, 10.32, fallback="coffee-table"),
        place("scopia:384", 0.88, 9.83, -73),
        place("scopia:384", 3.92, 9.83, 73),
    )
    await edit(
        paint(placed[0]["target"], "tread", "oak_wood_planks"),
        paint(placed[2]["target"], "pile", "wool_boucle", [202, 189, 162]),
        paint("wall:4", "side-a", "painted_brick", [216, 199, 179]),
    )
    for _ in range(300):
        state = await call("get_state")
        if not state["models_loading"] and not state["catalogue_loading"]:
            break
        await asyncio.sleep(0.2)
    if state["missing"] or state["models_loading"]:
        raise RuntimeError("Some models did not finish loading. Check the local libraries.")
    for floor in range(2):
        plan = await call("inspect_floor", floor=floor)
        report = await call("check_layout", floor=floor)
        print(plan["name"], len(plan["rooms"]), "rooms,", len(plan["items"]), "items")
        for issue in report["issues"]:
            print("  Review", issue)

    await call(
        "set_view",
        mode="room",
        room="Living & kitchen",
        eye=[4.57, 2.6, 1.49],
        look_at=[1.29, 5.24, 1.05],
        fov=59,
        aspect=1.5,
    )
    await call("save_view", name="Lounge")
    await call(
        "set_view",
        mode="house",
        aspect=1.5,
        eye=[-12, 27.2, 12.3],
        look_at=[4.75, 4.85, 1.94],
        fov=32,
    )
    await call("save_view", name="Garden")
    print("Saved project", await call("save_project"), flush=True)
    for fmt in ("nook", "pdf", "bundle"):
        print(fmt, (await call("export_project", format=fmt))["path"], flush=True)
    if args.render:
        for name in ("Lounge", "Garden"):
            await call("set_view", saved=name)
            job = await call("start_render", quality=args.render)
            while True:
                await asyncio.sleep(1)
                result = await call("render_status", job_id=job["job_id"])
                if result["status"] == "complete":
                    print(name, result["path"], flush=True)
                    break
                if result["status"] in ("failed", "cancelled"):
                    raise RuntimeError(result["error"])


async def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--live", action="store_true", help="Build in the enabled desktop window")
    parser.add_argument("--render", choices=["Draft", "Fine", "Print", "Ultra"])
    args = parser.parse_args()
    params = StdioServerParameters(
        command=str(args.binary.resolve()),
        env=os.environ.copy(),
        args=["--mcp" if args.live else "--mcp-headless"],
    )
    async with stdio_client(params) as (r, w), ClientSession(r, w) as session:
        await session.initialize()
        await build(session, args)


if __name__ == "__main__":
    asyncio.run(main())

# /// script
# requires-python = ">=3.11"
# dependencies = ["mcp>=1.20,<2", "jsonschema>=4"]
# ///
"""Drive Cozy Nook over real stdio with the official Python MCP client on Linux."""

import argparse
import asyncio
import base64
import os
import shutil
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

from jsonschema import Draft202012Validator
from mcp.client.stdio import stdio_client

from mcp import ClientSession, StdioServerParameters


def verify_export(path, signature):
    with path.open("rb") as f:
        assert f.read(len(signature)) == signature


async def verify_assets(call, items):
    """Place every model through the API. Bound the number of resident meshes."""
    await call("new_project", name="Catalogue check")
    await call(
        "apply_edits",
        operations=[
            {"op": "add_floor"},
            {"op": "use_floor", "floor": 0},
            {"op": "add_wall", "a": [0, 0], "b": [200, 0], "height": 20},
        ],
    )
    ordered = list(items.values())
    for i in range(0, len(ordered), 24):
        group = ordered[i : i + 24]
        ops = []
        for j, entry in enumerate(group):
            asset = entry["asset"]
            if entry["kind"] in ("door", "window"):
                ops.append(
                    {
                        "op": "add_opening",
                        "wall": 1,
                        "kind": entry["kind"].title(),
                        "offset": 4 + j * 8,
                        "asset": asset,
                    }
                )
            else:
                if asset == "floor-void":
                    ops.append({"op": "use_floor", "floor": 1})
                ops.append({"op": "place", "asset": asset, "position": [2 + j * 4, 4]})
                if asset == "floor-void":
                    ops.append({"op": "use_floor", "floor": 0})
        await call("apply_edits", operations=ops)
        for _ in range(300):
            state = await call("get_state")
            if not state["models_loading"]:
                break
            await asyncio.sleep(0.2)
        assert not state["missing"] and not state["models_loading"], state
        floor = await call("inspect_floor")
        placed = floor["items"] + floor["openings"]
        if any(e["asset"] == "floor-void" for e in group):
            placed.extend((await call("inspect_floor", floor=1))["items"])
        assert {obj["asset"] for obj in placed} == {e["asset"] for e in group}
        inventory = await call("find_items", limit=50)
        assert {obj["asset"] for obj in inventory["items"]} == {
            entry["asset"] for entry in group if entry["kind"] == "item"
        }
        for obj in inventory["items"]:
            assert obj["source"] == items[obj["asset"]]["source"]
        for entry in group:
            data = await call("get_asset", asset=entry["asset"])
            assert data["geometry"] in ("loaded", "procedural"), data
            if ":" in entry["asset"]:
                assert data["mesh_parts"] > 0
        await call("history", action="undo")
        print("Verified", i + len(group), "placements", flush=True)
    await call("history", action="undo")


async def run(args):
    with TemporaryDirectory() as work:
        env = os.environ.copy()
        if not args.live:
            if not sys.platform.startswith("linux"):
                raise RuntimeError("The test isolates local storage with XDG_DATA_HOME on Linux.")
            env["XDG_DATA_HOME"] = work
            if args.libraries:
                shutil.copytree(args.libraries, Path(work) / "cozy-nook/libraries")
        server = StdioServerParameters(
            command=str(args.binary.resolve()),
            args=["--mcp" if args.live else "--mcp-headless"],
            env=env,
        )
        async with (
            stdio_client(server) as (reader, writer),
            ClientSession(reader, writer) as session,
        ):
            hello = await session.initialize()
            assert hello.serverInfo.name == "cozy-nook"
            tools = {t.name: t for t in (await session.list_tools()).tools}
            for tool in tools.values():
                Draft202012Validator.check_schema(tool.inputSchema)
            print(hello.protocolVersion, len(tools), "tools", flush=True)

            async def call(name, /, error=False, picture=None, **params):
                Draft202012Validator(tools[name].inputSchema).validate(params)
                result = await session.call_tool(name, params)
                assert bool(result.isError) == error, (name, result.content[0])
                if error:
                    return result.content[0].text
                if picture:
                    block = result.content[-1]
                    assert block.type == "image"
                    image = base64.b64decode(block.data, validate=True)
                    assert len(image) > 400
                    if args.output:
                        args.output.mkdir(parents=True, exist_ok=True)
                        (args.output / picture).write_bytes(image)
                return result.structuredContent

            state = await call("get_state")
            assert state["mode"] == ("desktop" if args.live else "headless")
            assert state["access"] == "edit" and not state["render_busy"]
            if state["project"] and state["project"]["dirty"]:
                raise RuntimeError("Use a dedicated desktop with no unsaved edits.")
            for _ in range(150):
                if not state["catalogue_loading"]:
                    break
                await asyncio.sleep(0.2)
                state = await call("get_state")
            assert not state["catalogue_loading"]
            items = {}
            offset = 0
            while offset is not None:
                page = await call("search_catalog", limit=50, offset=offset)
                for item in page["items"]:
                    assert item["asset"] not in items
                    items[item["asset"]] = item
                offset = page["next_offset"]
            assert len(items) == state["catalogue_size"] == page["total"]
            assert "stairs" in items and "sofa" in items
            print(len(items), "unique catalogue IDs", state["sources"], flush=True)
            if args.all_assets:
                await verify_assets(call, items)
            if "haven:modern_arm_chair_01" in items:
                chair = await call(
                    "get_asset", asset="haven:modern_arm_chair_01", image=True, picture="chair.png"
                )
                assert chair["source"] == "downloaded"
            assert (await call("list_finishes", query="linen", palettes=True))["textures"]
            await call("get_asset", asset="missing:asset", error=True)
            await call("open_project", id="../bad", error=True)
            first = await call("new_project", name="Pine House")
            saved = await call("save_project")
            assert saved["id"] in [p["id"] for p in (await call("list_projects"))["projects"]]
            await call("new_project", name="Elm", template="elm")
            reopened = await call("open_project", id=saved["id"])
            assert reopened["project"]["name"] == "Pine House"
            assert reopened["revision"] > first["revision"]
            await call("save_project", update_id="wrong-project", error=True)
            room = {"op": "add_room", "a": [0, 0], "b": [6, 4], "name": "Living"}
            revision = reopened["revision"]
            dry = await call("apply_edits", operations=[room], preview=True)
            assert dry["revision"] == revision and not dry["applied"]
            failed = await call("apply_edits", operations=[room, room], error=True)
            assert "Operation 2" in failed
            assert (await call("get_state"))["revision"] == revision
            built = await call("apply_edits", operations=[room], expected_revision=revision)
            assert built["applied"]
            await call("apply_edits", operations=[room], expected_revision=revision, error=True)
            await call("new_project", name="Do not replace", error=True)
            undo = await call("history", action="undo")
            assert not undo["project"]["dirty"]
            await call("history", action="redo")
            plan = await call("inspect_floor", image=True, picture="plan.png")
            assert plan["rooms"][0]["name"] == "Living"
            assert len(plan["walls"]) == 4
            selected = await call("select_objects", targets=["Living"])
            assert selected["selection"] == ["room:1"]
            await call("select_objects", targets=["item:9999"], error=True)
            assert (await call("get_state"))["project"]["selection"] == ["room:1"]
            await call(
                "apply_edits",
                operations=[
                    {"op": "add_room", "a": [6, 0], "b": [9, 4], "name": "Entry"},
                    {"op": "add_opening", "kind": "Door", "wall": 2, "offset": 2.5},
                    {"op": "add_opening", "kind": "Window", "wall": 1, "offset": 2.8, "width": 2.2},
                    {"op": "add_floor", "source": "Shell", "name": "Upstairs"},
                    {"op": "set_room", "room": "Living", "name": "Bedroom"},
                    {"op": "use_floor", "floor": 0},
                ],
            )
            living = await call("inspect_floor", room="Living")
            assert len(living["walls"]) == 4 and len(living["openings"]) == 2
            assert len((await call("inspect_floor"))["walls"]) == 7
            await call("select_objects", targets=["Bedroom"], floor=1)
            assert (await call("get_state"))["project"]["floor"] == 1
            await call("select_objects", targets=["Living"], floor=0)
            asset = (
                "haven:modern_arm_chair_01" if "haven:modern_arm_chair_01" in items else "armchair"
            )
            result = await call(
                "apply_edits",
                operations=[
                    {"op": "place", "asset": "stairs", "position": [8, 2], "depth": 3.4},
                    {"op": "place", "asset": asset, "position": [1.25, 1.25], "rotation": 30},
                    {"op": "place", "asset": "floor-lamp", "position": [0.48, 0.55]},
                    {"op": "add_site", "kind": "Patio", "a": [0, 4.1], "b": [4, 6]},
                ],
            )
            stairs, chair, lamp, patio = [x["result"] for x in result["results"]]
            patio_info = await call("inspect_object", target=patio["target"])
            assert patio_info["asset"] == "site-patio"
            upper = await call("inspect_floor", floor=1)
            assert len(upper["floor_cutouts"]) == 1
            await call(
                "apply_edits",
                operations=[
                    {"op": "stairs", "id": stairs["id"], "steps": 17, "rails": "Left"},
                    {"op": "lamp", "id": lamp["id"], "intensity": 1.25, "warmth": 3000},
                    {"op": "set_item", "id": chair["id"], "rotation": 90, "mirror_x": True},
                    {"op": "move", "targets": [chair["target"]], "delta": [1, 1]},
                ],
            )
            for _ in range(120):
                status = await call("get_state")
                if not status["models_loading"]:
                    break
                await asyncio.sleep(0.2)
            assert not status["missing"]
            placed = await call("find_items", asset=asset, source=items[asset]["source"])
            assert placed["total"] == 1
            found = placed["items"][0]
            assert found["target"] == chair["target"] and found["floor"] == 0
            assert found["room"] == "Living" and found["position"] == [2.25, 2.25]
            info = await call("inspect_object", target=chair["target"])
            assert info["position"] == [2.25, 2.25] and info["mirror_x"] and info["rotation"] == 90
            if asset.startswith("haven:"):
                assert info["geometry"] == "loaded"
                assert (await call("get_asset", asset=asset))["mesh_parts"] > 0
            print(asset, info["geometry"], flush=True)
            await call(
                "apply_edits",
                operations=[
                    {"op": "roof", "kind": "Hip", "pitch": 26},
                    {
                        "op": "paint",
                        "target": "Living",
                        "slot": "floor",
                        "finish": {"texture": "american_walnut_veneer"},
                    },
                    {
                        "op": "paint",
                        "target": "wall:1",
                        "slot": "side-a",
                        "finish": {"texture": "brushed_concrete", "color": [225, 220, 210]},
                    },
                    {"op": "environment", "preset": "Day", "ground": "Grass", "lights_on": True},
                ],
            )
            living = await call("inspect_object", target="Living")
            assert living["finishes"]["floor"]["texture"] == "american_walnut_veneer"
            await call(
                "apply_edits",
                operations=[
                    {
                        "op": "paint",
                        "target": "Living",
                        "slot": "frame",
                        "finish": {"texture": "rough_linen"},
                    }
                ],
                error=True,
            )
            await call("set_view", mode="room", room="Living")
            await call("save_view", name="Inside")
            house = await call("set_view", mode="house", aspect=1.5)
            assert house["project"]["view"] == "house"
            await call("set_view", saved="Inside")
            await call(
                "set_view", eye=[5, 3.5, 1.6], look_at=[1, 1.5, 1.1], fov=66, move_by=[0.1, 0, 0]
            )
            view = (await call("get_state"))["project"]["camera"]
            assert abs(view["eye"][0] - 5.1) < 0.001 and abs(view["fov"] - 66) < 0.001
            assert (await call("render_status"))["status"] in (
                "idle",
                "complete",
                "failed",
                "cancelled",
            )
            await call("start_render", quality="bogus", error=True)
            if args.render:
                start = await call("start_render", quality="Draft")
                print("Rendering", start, flush=True)
                for _ in range(600):
                    status = await call("render_status", job_id=start["job_id"])
                    if status["status"] not in ("queued", "rendering"):
                        break
                    await asyncio.sleep(0.5)
                assert status["status"] == "complete", status
                print(status, flush=True)
                await call(
                    "render_status", job_id=start["job_id"], image=True, picture="inside.jpg"
                )
                if args.output:
                    shutil.copyfile(status["path"], args.output / "inside.png")
            await call(
                "apply_edits",
                operations=[{"op": "place", "asset": "chair", "position": [2.25, 2.25]}],
            )
            warnings = (await call("check_layout"))["issues"]
            assert any(w["kind"] == "overlap" and chair["target"] in w["targets"] for w in warnings)
            await call("history", action="undo")
            await call("save_project", update_id=saved["id"])
            if args.live:
                await call("capture_viewport", picture="viewport.jpg")
            else:
                await call("capture_viewport", error=True)
            for fmt, signature in [("nook", b"{"), ("pdf", b"%PDF"), ("bundle", b"PK")]:
                export = await call("export_project", format=fmt)
                path = Path(export["path"])
                verify_export(path, signature)
                if args.output:
                    shutil.copyfile(path, args.output / ("pine" + path.suffix))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--live", action="store_true", help="Use a dedicated test desktop")
    parser.add_argument("--libraries", type=Path, help="Copy a local libraries directory")
    parser.add_argument("--output", type=Path)
    parser.add_argument(
        "--all-assets", action="store_true", help="Place and verify every catalogue entry"
    )
    parser.add_argument("--render", action="store_true")
    asyncio.run(run(parser.parse_args()))

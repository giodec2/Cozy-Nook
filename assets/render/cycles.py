"""Reconstruct the native viewport's mesh snapshot for an offline photorealistic Cycles still."""
import bpy
import json
import math
from mathutils import Matrix, Vector
from pathlib import Path
import sys

folder = Path(sys.argv[sys.argv.index("--") + 1])
data = json.loads((folder / "scene.json").read_text())
bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene
scene.render.engine = "CYCLES"

# Enable GPU acceleration automatically when available, falling back cleanly to CPU.
active_device = "CPU"
try:
    prefs = bpy.context.preferences.addons["cycles"].preferences
    for backend in ("OPTIX", "CUDA", "HIP", "ONEAPI", "METAL"):
        try:
            prefs.compute_device_type = backend
            if hasattr(prefs, "refresh_devices"):
                prefs.refresh_devices()
            else:
                prefs.get_devices()
            gpus = [d for d in prefs.devices if d.type == backend]
            if gpus:
                for d in prefs.devices:
                    d.use = d.type == backend
                scene.cycles.device = "GPU"
                active_device = f"GPU · {backend} ({gpus[0].name})"
                break
        except Exception:
            continue
except Exception:
    pass
print(f"COZY_NOOK_DEVICE: {active_device}", flush=True)

# High-quality Cycles path tracing defaults with adaptive sampling & OIDN denoising.
scene.cycles.samples = data["samples"]
scene.cycles.use_adaptive_sampling = True
scene.cycles.adaptive_threshold = 0.015
scene.cycles.use_denoising = True
if hasattr(scene.cycles, "denoising_input_passes"):
    try:
        scene.cycles.denoising_input_passes = "RGB_ALBEDO_NORMAL"
    except Exception:
        pass
scene.cycles.max_bounces = 8
scene.cycles.diffuse_bounces = 4
scene.cycles.glossy_bounces = 4
scene.cycles.transmission_bounces = 6
scene.cycles.transparent_max_bounces = 8
scene.cycles.sample_clamp_indirect = 8.0

# Modern AgX filmic tone mapping with time-of-day calibrated exposure.
for vt, look in [
    ("AgX", "AgX - Medium High Contrast"),
    ("AgX", "AgX - Base Contrast"),
    ("Filmic", "Medium High Contrast"),
    ("Standard", "None"),
]:
    try:
        scene.view_settings.view_transform = vt
        scene.view_settings.look = look
        break
    except Exception:
        continue
scene.view_settings.exposure = float(data.get("exposure", 0.0))

basis = Matrix.Rotation(math.pi / 2, 4, "X")


def matrix(columns):
    return Matrix([columns[i:i + 4] for i in range(0, 16, 4)]).transposed()


def mix_color(nodes, links, blend_type, factor, color_a, color_b):
    node = nodes.new("ShaderNodeMix")
    node.data_type = "RGBA"
    node.blend_type = blend_type
    node.clamp_factor = True
    if isinstance(factor, (int, float)):
        node.inputs["Factor"].default_value = factor
    else:
        links.new(factor, node.inputs["Factor"])
    if isinstance(color_a, (tuple, list)):
        node.inputs["A"].default_value = color_a
    else:
        links.new(color_a, node.inputs["A"])
    if isinstance(color_b, (tuple, list)):
        node.inputs["B"].default_value = color_b
    else:
        links.new(color_b, node.inputs["B"])
    return node.outputs["Result"]


def texture(material, index, color_space):
    node = material.node_tree.nodes.new("ShaderNodeTexImage")
    node.image = bpy.data.images.load(str(folder / f"{index}.png"), check_existing=True)
    node.image.colorspace_settings.name = color_space
    return node


def setup_world():
    scene.world = bpy.data.worlds.new("Sky")
    if scene.world.node_tree is None:
        scene.world.use_nodes = True
    nt = scene.world.node_tree
    nodes = nt.nodes
    links = nt.links
    nodes.clear()

    out = nodes.new("ShaderNodeOutputWorld")
    bg = nodes.new("ShaderNodeBackground")
    links.new(bg.outputs["Background"], out.inputs["Surface"])

    elev_deg = float(data.get("sun_elevation_deg", 35.0))
    ground_kind = data.get("ground", "studio")
    sun_dir_raw = data.get("sun_dir")
    if sun_dir_raw is not None:
        sun_vec = (basis.to_3x3() @ Vector(sun_dir_raw)).normalized()
    else:
        angle = math.radians(data["sun"])
        sun_vec = (basis.to_3x3() @ Vector((8 * math.cos(angle), 9, 8 * math.sin(angle)))).normalized()

    # In Blender Sky Texture, sun_rotation = 0 points along +Y/-Y; match exact XY azimuth.
    sun_rotation = math.atan2(sun_vec.x, sun_vec.y)

    if elev_deg >= -1.0:
        # Physical atmospheric sky (Multiple Scattering on Blender 5+, Nishita on Blender 4.2-4.5).
        sky = nodes.new("ShaderNodeTexSky")
        available = [item.identifier for item in sky.bl_rna.properties["sky_type"].enum_items]
        for candidate in ("MULTIPLE_SCATTERING", "NISHITA", "SINGLE_SCATTERING", "HOSEK_WILKIE"):
            if candidate in available:
                sky.sky_type = candidate
                break
        if hasattr(sky, "sun_disc"):
            sky.sun_disc = True
        if hasattr(sky, "sun_elevation"):
            sky.sun_elevation = math.radians(max(elev_deg, 0.8))
        if hasattr(sky, "sun_rotation"):
            sky.sun_rotation = sun_rotation
        if hasattr(sky, "sun_size"):
            sky.sun_size = math.radians(1.4)
        if hasattr(sky, "sun_intensity"):
            sky.sun_intensity = 0.85 if ground_kind != "studio" else 0.72
        if hasattr(sky, "air_density"):
            sky.air_density = 1.0
        if hasattr(sky, "aerosol_density"):
            sky.aerosol_density = 1.15
        elif hasattr(sky, "dust_density"):
            sky.dust_density = 1.15
        if hasattr(sky, "ozone_density"):
            sky.ozone_density = 1.35
        if hasattr(sky, "ground_albedo"):
            sky.ground_albedo = 0.22 if ground_kind == "grass" else 0.36

        links.new(sky.outputs["Color"], bg.inputs["Color"])
        # Calibrate physical sky radiance so midday grass/walls stay rich and lamps balance well.
        horizon_t = min(max((elev_deg + 1.0) / 14.0, 0.0), 1.0)
        base_strength = 0.16 if ground_kind == "studio" else 0.20
        bg.inputs["Strength"].default_value = base_strength * (0.50 + 0.50 * horizon_t)
    elif elev_deg >= -6.0:
        # Civil twilight / blue hour sky gradient with warm horizon glow.
        coord = nodes.new("ShaderNodeTexCoord")
        sep = nodes.new("ShaderNodeSeparateXYZ")
        ramp = nodes.new("ShaderNodeValToRGB")
        ramp.color_ramp.elements[0].position = 0.0
        ramp.color_ramp.elements[0].color = (0.34, 0.16, 0.14, 1.0)
        mid = ramp.color_ramp.elements.new(0.14)
        mid.color = (0.10, 0.13, 0.28, 1.0)
        ramp.color_ramp.elements[1].position = 0.55
        ramp.color_ramp.elements[1].color = (0.022, 0.038, 0.095, 1.0)
        links.new(coord.outputs["Generated"], sep.inputs["Vector"])
        links.new(sep.outputs["Z"], ramp.inputs["Fac"])
        links.new(ramp.outputs["Color"], bg.inputs["Color"])
        bg.inputs["Strength"].default_value = 0.95
    else:
        # Deep starry night sky + subtle directional moonlight.
        coord = nodes.new("ShaderNodeTexCoord")
        sep = nodes.new("ShaderNodeSeparateXYZ")
        ramp = nodes.new("ShaderNodeValToRGB")
        ramp.color_ramp.elements[0].position = 0.0
        ramp.color_ramp.elements[0].color = (0.016, 0.028, 0.068, 1.0)
        ramp.color_ramp.elements[1].position = 0.45
        ramp.color_ramp.elements[1].color = (0.003, 0.0065, 0.022, 1.0)
        links.new(coord.outputs["Generated"], sep.inputs["Vector"])
        links.new(sep.outputs["Z"], ramp.inputs["Fac"])

        # Crisp procedural stars in upper sky hemisphere.
        vor = nodes.new("ShaderNodeTexVoronoi")
        vor.inputs["Scale"].default_value = 220.0
        links.new(coord.outputs["Generated"], vor.inputs["Vector"])
        star_ramp = nodes.new("ShaderNodeValToRGB")
        star_ramp.color_ramp.elements[0].position = 0.0
        star_ramp.color_ramp.elements[0].color = (1.0, 0.98, 0.95, 1.0)
        star_ramp.color_ramp.elements[1].position = 0.055
        star_ramp.color_ramp.elements[1].color = (0.0, 0.0, 0.0, 1.0)
        links.new(vor.outputs["Distance"], star_ramp.inputs["Fac"])

        horiz_mask = nodes.new("ShaderNodeMapRange")
        horiz_mask.clamp = True
        horiz_mask.inputs["From Min"].default_value = 0.03
        horiz_mask.inputs["From Max"].default_value = 0.16
        links.new(sep.outputs["Z"], horiz_mask.inputs["Value"])

        star_fade = nodes.new("ShaderNodeMath")
        star_fade.operation = "MULTIPLY"
        links.new(star_ramp.outputs["Color"], star_fade.inputs[0])
        links.new(horiz_mask.outputs["Result"], star_fade.inputs[1])

        night_sky = mix_color(
            nodes,
            links,
            "ADD",
            star_fade.outputs["Value"],
            ramp.outputs["Color"],
            (2.1, 2.2, 2.6, 1.0),
        )
        links.new(night_sky, bg.inputs["Color"])
        bg.inputs["Strength"].default_value = 1.05

        moon = bpy.data.lights.new("Moonlight", "SUN")
        moon.energy = 0.34
        moon.color = (0.64, 0.77, 1.0)
        moon.angle = math.radians(2.8)
        moon_obj = bpy.data.objects.new("Moonlight", moon)
        scene.collection.objects.link(moon_obj)
        moon_obj.rotation_euler = (-sun_vec).to_track_quat("-Z", "Y").to_euler()


setup_world()

materials = []
for m in data["materials"]:
    mat = bpy.data.materials.new("Finish")
    if mat.node_tree is None:
        mat.use_nodes = True
    nodes = mat.node_tree.nodes
    link = mat.node_tree.links.new
    out = next((n for n in nodes if n.type == "OUTPUT_MATERIAL"), None)
    shader = nodes.get("Principled BSDF")

    if m.get("water", False):
        shader.inputs["Base Color"].default_value = (0.70, 0.93, 0.97, 1.0)
        shader.inputs["Roughness"].default_value = 0.045
        shader.inputs["IOR"].default_value = 1.333
        shader.inputs["Transmission Weight"].default_value = 0.98
        absorption = nodes.new("ShaderNodeVolumeAbsorption")
        absorption.inputs["Color"].default_value = (0.05, 0.67, 0.80, 1.0)
        absorption.inputs["Density"].default_value = 0.42
        link(absorption.outputs["Volume"], out.inputs["Volume"])
        # Keep the liner sunlit when reflective caustics are disabled.
        light_path = nodes.new("ShaderNodeLightPath")
        shadow = nodes.new("ShaderNodeBsdfTransparent")
        shade = nodes.new("ShaderNodeMixShader")
        link(light_path.outputs["Is Shadow Ray"], shade.inputs[0])
        link(shader.outputs["BSDF"], shade.inputs[1])
        link(shadow.outputs["BSDF"], shade.inputs[2])
        link(shade.outputs["Shader"], out.inputs["Surface"])
        waves = nodes.new("ShaderNodeTexNoise")
        waves.inputs["Scale"].default_value = 2.8
        waves.inputs["Detail"].default_value = 3.5
        geom = nodes.new("ShaderNodeNewGeometry")
        link(geom.outputs["Position"], waves.inputs["Vector"])
        ripples = nodes.new("ShaderNodeBump")
        ripples.inputs["Strength"].default_value = 0.19
        ripples.inputs["Distance"].default_value = 0.12
        link(waves.outputs["Fac"], ripples.inputs["Height"])
        link(ripples.outputs["Normal"], shader.inputs["Normal"])
        materials.append(mat)
        continue

    if m.get("glass", False):
        # Architectural glass: crystal-clear sunlight transmission + realistic Fresnel reflections.
        nodes.clear()
        out = nodes.new("ShaderNodeOutputMaterial")
        transparent = nodes.new("ShaderNodeBsdfTransparent")
        transparent.inputs["Color"].default_value = (0.96, 0.99, 1.0, 1.0)
        glossy = nodes.new("ShaderNodeBsdfGlossy")
        glossy.inputs["Color"].default_value = (0.92, 0.97, 1.0, 1.0)
        glossy.inputs["Roughness"].default_value = 0.02
        lw = nodes.new("ShaderNodeLayerWeight")
        lw.inputs["Blend"].default_value = 0.14
        glass_mix = nodes.new("ShaderNodeMixShader")
        link(lw.outputs["Fresnel"], glass_mix.inputs["Fac"])
        link(transparent.outputs["BSDF"], glass_mix.inputs[1])
        link(glossy.outputs["BSDF"], glass_mix.inputs[2])

        lp = nodes.new("ShaderNodeLightPath")
        shadow_mix = nodes.new("ShaderNodeMixShader")
        link(lp.outputs["Is Shadow Ray"], shadow_mix.inputs["Fac"])
        link(glass_mix.outputs["Shader"], shadow_mix.inputs[1])
        link(transparent.outputs["BSDF"], shadow_mix.inputs[2])
        link(shadow_mix.outputs["Shader"], out.inputs["Surface"])
        materials.append(mat)
        continue

    shader.inputs["Base Color"].default_value = m["color"]
    shader.inputs["Alpha"].default_value = m["color"][3]
    shader.inputs["Metallic"].default_value = m["metallic"]
    shader.inputs["Roughness"].default_value = m["roughness"]

    base_color_socket = None
    if m["texture"] is not None:
        tex = texture(mat, m["texture"], "sRGB")
        mixed = mix_color(nodes, mat.node_tree.links, "MULTIPLY", 1.0, m["color"], tex.outputs["Color"])
        base_color_socket = mixed
        link(mixed, shader.inputs["Base Color"])
        alpha = nodes.new("ShaderNodeMath")
        alpha.operation = "MULTIPLY"
        alpha.inputs[1].default_value = m["color"][3]
        link(tex.outputs["Alpha"], alpha.inputs[0])
        link(alpha.outputs[0], shader.inputs["Alpha"])

    # Break up large-scale tile repetition on exterior grass & stone ground planes.
    ground_type = m.get("ground")
    if ground_type in ("grass", "stone") and base_color_socket is not None:
        geom = nodes.new("ShaderNodeNewGeometry")
        macro = nodes.new("ShaderNodeTexNoise")
        macro.inputs["Scale"].default_value = 0.16 if ground_type == "grass" else 0.22
        macro.inputs["Detail"].default_value = 5.0
        macro.inputs["Roughness"].default_value = 0.62
        link(geom.outputs["Position"], macro.inputs["Vector"])

        ramp = nodes.new("ShaderNodeValToRGB")
        if ground_type == "grass":
            ramp.color_ramp.elements[0].position = 0.25
            ramp.color_ramp.elements[0].color = (0.72, 0.78, 0.66, 1.0)
            ramp.color_ramp.elements[1].position = 0.78
            ramp.color_ramp.elements[1].color = (1.06, 1.10, 0.90, 1.0)
        else:
            ramp.color_ramp.elements[0].position = 0.22
            ramp.color_ramp.elements[0].color = (0.86, 0.85, 0.82, 1.0)
            ramp.color_ramp.elements[1].position = 0.78
            ramp.color_ramp.elements[1].color = (1.08, 1.06, 1.03, 1.0)
        link(macro.outputs["Fac"], ramp.inputs["Fac"])
        varied = mix_color(
            nodes,
            mat.node_tree.links,
            "MULTIPLY",
            0.85,
            base_color_socket,
            ramp.outputs["Color"],
        )
        link(varied, shader.inputs["Base Color"])

        rough_map = nodes.new("ShaderNodeMapRange")
        rough_map.clamp = True
        rough_map.inputs["To Min"].default_value = 0.86 if ground_type == "grass" else 0.74
        rough_map.inputs["To Max"].default_value = 0.98 if ground_type == "grass" else 0.92
        link(macro.outputs["Fac"], rough_map.inputs["Value"])
        link(rough_map.outputs["Result"], shader.inputs["Roughness"])

    if m["normal"] is not None:
        tex = texture(mat, m["normal"], "Non-Color")
        normal = nodes.new("ShaderNodeNormalMap")
        normal.inputs["Strength"].default_value = 0.95 if ground_type == "grass" else 1.0
        link(tex.outputs["Color"], normal.inputs["Color"])
        link(normal.outputs["Normal"], shader.inputs["Normal"])

    if m["metal_rough"] is not None:
        tex = texture(mat, m["metal_rough"], "Non-Color")
        channels = nodes.new("ShaderNodeSeparateColor")
        link(tex.outputs["Color"], channels.inputs[0])
        for channel, field in [("Green", "Roughness"), ("Blue", "Metallic")]:
            product = nodes.new("ShaderNodeMath")
            product.operation = "MULTIPLY"
            product.inputs[1].default_value = m[field.lower()]
            link(channels.outputs[channel], product.inputs[0])
            link(product.outputs[0], shader.inputs[field])

    em = m.get("emissive", [0.0, 0.0, 0.0])
    em_peak = max(em[0], em[1], em[2])
    if em_peak > 0.01:
        if "Emission Color" in shader.inputs and "Emission Strength" in shader.inputs:
            warm_tint = (em[0] / em_peak, em[1] / em_peak, em[2] / em_peak, 1.0)
            if m.get("lamp_shade"):
                # Modulate lampshade glow by its fabric/glass color so red/colored shades glow richly.
                shade_src = base_color_socket if base_color_socket is not None else tuple(m["color"])
                tinted_glow = mix_color(nodes, mat.node_tree.links, "MULTIPLY", 1.0, shade_src, warm_tint)
                link(tinted_glow, shader.inputs["Emission Color"])
                shader.inputs["Emission Strength"].default_value = min(em_peak * 0.65, 1.45)
            else:
                shader.inputs["Emission Color"].default_value = warm_tint
                shader.inputs["Emission Strength"].default_value = min(em_peak * 1.4, 22.0)

    # Give lit lampshades subtle warm fabric translucency so internal bulbs glow naturally.
    if m.get("lamp_shade", False) and out is not None:
        translucent = nodes.new("ShaderNodeBsdfTranslucent")
        if base_color_socket is not None:
            link(base_color_socket, translucent.inputs["Color"])
        else:
            translucent.inputs["Color"].default_value = m["color"]
        shade_mix = nodes.new("ShaderNodeMixShader")
        shade_mix.inputs["Fac"].default_value = 0.35
        link(shader.outputs["BSDF"], shade_mix.inputs[1])
        link(translucent.outputs["BSDF"], shade_mix.inputs[2])
        link(shade_mix.outputs["Shader"], out.inputs["Surface"])

    materials.append(mat)

meshes = []
for g in data["geometry"]:
    mesh = bpy.data.meshes.new("Geometry")
    indices = g["indices"]
    mesh.from_pydata(g["positions"], [], list(zip(indices[::3], indices[1::3], indices[2::3])))
    mesh.update()
    uv = mesh.uv_layers.new(name="UVMap")
    uv.data.foreach_set("uv", [v for i in indices for v in (g["uvs"][i][0], 1 - g["uvs"][i][1])])
    mesh.polygons.foreach_set("use_smooth", [True] * len(mesh.polygons))
    mesh.normals_split_custom_set_from_vertices(g["normals"])
    if materials:
        mesh.materials.append(materials[0])
    meshes.append(mesh)

for item in data["objects"]:
    obj = bpy.data.objects.new("Plan object", meshes[item["geometry"]])
    scene.collection.objects.link(obj)
    obj.matrix_world = basis @ matrix(item["transform"])
    obj.material_slots[0].link = "OBJECT"
    obj.material_slots[0].material = materials[item["material"]]
    # Allow internal lamp bulb light to radiate cleanly through lit lampshades.
    if item.get("lamp_shade", False) and hasattr(obj, "visible_shadow"):
        obj.visible_shadow = False
    # In a cutaway photo open the ceiling to skylight as well as the camera.
    # Otherwise deep rooms are nearly black in daylight. Eye-level shots keep it.
    if item.get("camera_hidden", False):
        obj.hide_render = True

def lamp_linear(c):
    # Natural camera white-balance adaptation: warm and inviting without oversaturating orange.
    return max(0.0, min(1.0, float(c))) ** 1.15


# Practical interior & exterior lamp light sources.
for idx, light_data in enumerate(data.get("lights", [])):
    lamp = bpy.data.lights.new(f"Lamp_{idx}", "POINT")
    lamp.energy = float(light_data["watts"])
    lamp.color = tuple(lamp_linear(c) for c in light_data["color"])
    lamp.shadow_soft_size = float(light_data["radius"])
    lamp_obj = bpy.data.objects.new(f"Lamp_{idx}", lamp)
    scene.collection.objects.link(lamp_obj)
    lamp_obj.location = basis @ Vector(light_data["position"])

camera = bpy.data.cameras.new("Camera")
camera.sensor_fit = "VERTICAL"
camera.sensor_height = 24
camera.lens = camera.sensor_height / (2 * math.tan(data["fov"] / 2))
obj = bpy.data.objects.new("Camera", camera)
scene.collection.objects.link(obj)
obj.matrix_world = basis @ matrix(data["camera"])
scene.camera = obj

scene.render.resolution_x, scene.render.resolution_y = data["resolution"]
scene.render.resolution_percentage = 100
scene.render.image_settings.file_format = "PNG"
scene.render.filepath = str(folder / "photo.png")
try:
    bpy.ops.render.render(write_still=True)
except RuntimeError:
    # Drivers can expose a GPU yet run out of memory when the scene is loaded.
    if active_device == "CPU":
        raise
    print("COZY_NOOK_DEVICE: CPU (GPU retry)", flush=True)
    scene.cycles.device = "CPU"
    bpy.ops.render.render(write_still=True)

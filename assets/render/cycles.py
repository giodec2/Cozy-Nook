"""Reconstruct the native viewport's mesh snapshot for an offline Cycles still."""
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
scene.cycles.samples = data["samples"]
scene.cycles.use_denoising = True
scene.world = bpy.data.worlds.new("Sky")
scene.world.use_nodes = True
background = scene.world.node_tree.nodes.get("Background")
background.inputs["Color"].default_value = (0.78, 0.85, 1.0, 1.0)
background.inputs["Strength"].default_value = 0.60
basis = Matrix.Rotation(math.pi / 2, 4, "X")

def matrix(columns):
    return Matrix([columns[i:i + 4] for i in range(0, 16, 4)]).transposed()

def texture(material, index, color_space):
    node = material.node_tree.nodes.new("ShaderNodeTexImage")
    node.image = bpy.data.images.load(str(folder / f"{index}.png"), check_existing=True)
    node.image.colorspace_settings.name = color_space
    return node

materials = []
for m in data["materials"]:
    mat = bpy.data.materials.new("Finish")
    mat.use_nodes = True
    nodes = mat.node_tree.nodes
    link = mat.node_tree.links.new
    shader = nodes.get("Principled BSDF")
    shader.inputs["Base Color"].default_value = m["color"]
    shader.inputs["Alpha"].default_value = m["color"][3]
    shader.inputs["Metallic"].default_value = m["metallic"]
    shader.inputs["Roughness"].default_value = m["roughness"]
    if m["texture"] is not None:
        tex = texture(mat, m["texture"], "sRGB")
        mix = nodes.new("ShaderNodeMixRGB")
        mix.blend_type = "MULTIPLY"
        mix.inputs[0].default_value = 1.0
        mix.inputs[1].default_value = m["color"]
        link(tex.outputs["Color"], mix.inputs[2])
        link(mix.outputs[0], shader.inputs["Base Color"])
        alpha = nodes.new("ShaderNodeMath")
        alpha.operation = "MULTIPLY"
        alpha.inputs[1].default_value = m["color"][3]
        link(tex.outputs["Alpha"], alpha.inputs[0])
        link(alpha.outputs[0], shader.inputs["Alpha"])
    if m["normal"] is not None:
        tex = texture(mat, m["normal"], "Non-Color")
        normal = nodes.new("ShaderNodeNormalMap")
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
    mesh.materials.append(materials[0])
    meshes.append(mesh)

for item in data["objects"]:
    obj = bpy.data.objects.new("Plan object", meshes[item["geometry"]])
    scene.collection.objects.link(obj)
    obj.matrix_world = basis @ matrix(item["transform"])
    obj.material_slots[0].link = "OBJECT"
    obj.material_slots[0].material = materials[item["material"]]

sun = bpy.data.lights.new("Daylight", "SUN")
sun.energy = 3.2
sun.angle = math.radians(3.0)
obj = bpy.data.objects.new("Daylight", sun)
scene.collection.objects.link(obj)
angle = math.radians(data["sun"])
direction = basis.to_3x3() @ Vector((-8 * math.cos(angle), -9, -8 * math.sin(angle)))
obj.rotation_euler = direction.to_track_quat("-Z", "Y").to_euler()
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
bpy.ops.render.render(write_still=True)

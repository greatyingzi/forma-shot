"""Station shot with real rigged characters (Blender, direct — no DSL bridge).

The hand-built forma mannequin could not walk convincingly, so the humans here
are rigged glTF assets with real walk cycles; forma still owns the set and all
the placement numbers.
"""
import bpy, math, os, sys, time
from mathutils import Vector

OUT = os.environ.get("OUT", "/tmp/station_shot")
SAMPLES = int(os.environ.get("SAMPLES", "24"))
FRAMES = int(os.environ.get("FRAMES", "96"))
FPS = 24
os.makedirs(OUT, exist_ok=True)

bpy.ops.wm.read_factory_settings(use_empty=True)
sc = bpy.context.scene
sc.render.fps = FPS
sc.render.resolution_x, sc.render.resolution_y = 1280, 720
sc.render.engine = 'BLENDER_EEVEE'
try:
    sc.eevee.taa_render_samples = SAMPLES
except Exception:
    pass
sc.render.image_settings.file_format = 'PNG'

_CLAY_CACHE = {}

def clay_mat(value):
    key = round(value, 3)
    if key in _CLAY_CACHE:
        return _CLAY_CACHE[key]
    m = bpy.data.materials.new("clay_%s" % key)
    m.use_nodes = True
    b = m.node_tree.nodes["Principled BSDF"]
    b.inputs["Base Color"].default_value = (value, value, value * 1.005, 1.0)
    b.inputs["Roughness"].default_value = 0.72
    _CLAY_CACHE[key] = m
    return m

def clay(obj, value):
    """Replace every material slot with a flat grey — textures must go away."""
    if obj.type != 'MESH':
        return
    m = clay_mat(value)
    obj.data.materials.clear()
    obj.data.materials.append(m)
    for p in obj.data.polygons:
        p.material_index = 0

# ---------- set (built by forma) ----------
bpy.ops.import_scene.gltf(filepath="/Users/liheng/work/forma/examples/station.glb")
for o in bpy.data.objects:
    clay(o, 0.74)

# ---------- characters ----------
def actor(path, action, scale, loc, yaw_deg, value, start_frame=0):
    before = set(bpy.data.objects)
    bpy.ops.import_scene.gltf(filepath=path)
    new = [o for o in bpy.data.objects if o not in before]
    arm = next((o for o in new if o.type == 'ARMATURE'), None)
    for o in new:
        if o.type == 'MESH':
            clay(o, value)
    holder = bpy.data.objects.new("holder_" + os.path.basename(path), None)
    sc.collection.objects.link(holder)
    holder.location = Vector(loc)
    holder.rotation_euler = (0, 0, math.radians(yaw_deg))
    for o in new:
        if o.parent is None:
            o.parent = holder
    if scale != 1.0:
        for o in new:
            if o.type == 'ARMATURE':
                o.scale = (o.scale.x * scale, o.scale.y * scale, o.scale.z * scale)
    if action and arm is not None:
        act = bpy.data.actions.get(action)
        if act:
            if arm.animation_data is None:
                arm.animation_data_create()
            arm.animation_data.action = act
            try:
                slots = arm.animation_data.action_suitable_slots
                if slots:
                    arm.animation_data.action_slot = slots[0]
            except Exception as e:
                print("slot warn", e)
    return holder

# father: soldier with a real Walk cycle, crossing the platform
actor("/Users/liheng/work/forma/assets/soldier_walk.glb", "Walk", 1.0,
      (5.6, 1.55, 1.0), -90, 0.97)
# child: smaller figure, idle
actor("/Users/liheng/work/forma/assets/cesium_man.glb", "Anim_0", 0.82,
      (1.2, 1.66, 1.0), -90, 0.97)

# ---------- lights / world ----------
w = bpy.data.worlds.new("W"); w.use_nodes = True
w.node_tree.nodes["Background"].inputs[0].default_value = (0.60, 0.61, 0.64, 1.0)
w.node_tree.nodes["Background"].inputs[1].default_value = 0.9
sc.world = w
def area(name, loc, energy, size, rot):
    d = bpy.data.lights.new(name, 'AREA'); d.energy = energy; d.size = size
    o = bpy.data.objects.new(name, d); o.location = loc; o.rotation_euler = rot
    sc.collection.objects.link(o)
area("key", (9.0, -7.0, 9.0), 4200, 8.0, (math.radians(42), 0, math.radians(52)))
area("fill", (-8.0, -5.0, 5.0), 1300, 9.0, (math.radians(70), 0, math.radians(-62)))
area("rim", (0.0, 9.0, 7.0), 2300, 7.0, (math.radians(-42), 0, math.radians(180)))

# ---------- camera ----------
camd = bpy.data.cameras.new("Cam"); camd.lens = 40
cam = bpy.data.objects.new("Cam", camd); sc.collection.objects.link(cam); sc.camera = cam
def look_at(obj, target):
    d = Vector(target) - obj.location
    obj.rotation_euler = d.to_track_quat('-Z', 'Y').to_euler()

# slow push-in along the platform, tracks on the right
for i in (0, FRAMES):
    u = i / float(FRAMES)
    cam.location = Vector((10.4 - 0.9 * u, 3.30 - 0.10 * u, 3.05 - 0.04 * u))
    look_at(cam, (4.2 - 1.0 * u, 1.20, 1.90))
    cam.keyframe_insert("location", frame=i + 1)
    cam.keyframe_insert("rotation_euler", frame=i + 1)

# walk the father across the platform, matched to a 1.4 m stride per cycle
father = bpy.data.objects.get("holder_soldier_walk.glb")
if father:
    for i in (0, FRAMES):
        u = i / float(FRAMES)
        # 0.836 m stride per 1.033 s cycle = 0.81 m/s, so the feet stop sliding
        father.location = Vector((5.7 - 3.24 * u, 1.45, 1.0))
        father.keyframe_insert("location", frame=i + 1)

def make_depth_material(near, far):
    """EEVEE-friendly depth: emission colour = normalised camera Z distance.
    Works without the compositor, which keeps changing across Blender versions."""
    m = bpy.data.materials.new("depth")
    m.use_nodes = True
    nt = m.node_tree
    for n in list(nt.nodes):
        nt.nodes.remove(n)
    out = nt.nodes.new("ShaderNodeOutputMaterial")
    em = nt.nodes.new("ShaderNodeEmission")
    cam = nt.nodes.new("ShaderNodeCameraData")
    div = nt.nodes.new("ShaderNodeMath"); div.operation = 'DIVIDE'; div.inputs[1].default_value = (far - near)
    sub = nt.nodes.new("ShaderNodeMath"); sub.operation = 'SUBTRACT'; sub.inputs[1].default_value = near
    inv = nt.nodes.new("ShaderNodeMath"); inv.operation = 'SUBTRACT'; inv.inputs[0].default_value = 1.0
    nt.links.new(cam.outputs["View Z Depth"], sub.inputs[0])
    nt.links.new(sub.outputs[0], div.inputs[0])
    nt.links.new(div.outputs[0], inv.inputs[1])
    nt.links.new(inv.outputs[0], em.inputs["Color"])
    em.inputs["Strength"].default_value = 1.0
    nt.links.new(em.outputs[0], out.inputs["Surface"])
    return m

sc.frame_start, sc.frame_end = 1, FRAMES
t0 = time.time()
for fr in range(1, FRAMES + 1):
    sc.frame_set(fr)
    sc.render.filepath = os.path.join(OUT, "f%04d.png" % (fr - 1))
    bpy.ops.render.render(write_still=True)
rgb_wall = time.time() - t0

# --- depth pass: swap every mesh to the depth material and render again ---
DEPTH = os.path.join(OUT, "depth")
os.makedirs(DEPTH, exist_ok=True)
dm = make_depth_material(4.0, 22.0)
meshes = [o for o in bpy.data.objects if o.type == 'MESH']
orig = {}
for o in meshes:
    orig[o.name] = [s.material for s in o.material_slots]
    o.data.materials.clear()
    o.data.materials.append(dm)
    for p in o.data.polygons:
        p.material_index = 0
try:
    sc.eevee.taa_render_samples = 1
except Exception:
    pass
sc.render.image_settings.color_mode = 'BW'
t1 = time.time()
for fr in range(1, FRAMES + 1):
    sc.frame_set(fr)
    sc.render.filepath = os.path.join(DEPTH, "d%04d.png" % (fr - 1))
    bpy.ops.render.render(write_still=True)
depth_wall = time.time() - t1
for o in meshes:
    o.data.materials.clear()
    for m in orig[o.name]:
        o.data.materials.append(m)
    for p in o.data.polygons:
        p.material_index = 0
print("SHOT_OK frames=%d rgb=%.1fs depth=%.1fs per_frame=%.2fs" % (FRAMES, rgb_wall, depth_wall, (rgb_wall + depth_wall) / FRAMES))

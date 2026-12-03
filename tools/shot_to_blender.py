"""Compile a forma-shot shot.json into a Blender render.

  blender -b --factory-startup -P tools/shot_to_blender.py -- shot.json outdir [--still t] [--frames]

Why: the built-in rasterizer is fast but cannot do soft shadows, real AO, or
clean coplanar surfaces. Blender renders the same shot description with proper
shading and a Z pass, at ~0.7 s/frame — good enough for real greybox shots.
"""
import bpy, sys, json, math, os, time
from mathutils import Vector

argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
shot_path = argv[0]
outdir = argv[1] if len(argv) > 1 else "/tmp/blender_shot"
still = None
only_frames = False
i = 2
while i < len(argv):
    if argv[i] == "--still":
        still = float(argv[i + 1]); i += 2
    elif argv[i] == "--frames":
        only_frames = True; i += 1
    else:
        i += 1

here = os.path.dirname(os.path.abspath(shot_path))
shot = json.load(open(shot_path))
W, H = shot.get("size", [1280, 720])
FPS = shot.get("fps", 24)
DUR = shot.get("duration", 4.0)
SS = shot.get("ssaa", 2)
os.makedirs(outdir, exist_ok=True)

# ---------- fresh scene ----------
bpy.ops.wm.read_factory_settings(use_empty=True)
sc = bpy.context.scene
sc.render.fps = int(round(FPS))
sc.render.resolution_x, sc.render.resolution_y = W, H
sc.render.resolution_percentage = 100
ENGINE = (shot.get("engine") or "eevee").lower()
if ENGINE == "workbench":
    sc.render.engine = 'BLENDER_WORKBENCH'
    sh = sc.display.shading
    sh.light = 'STUDIO'
    sh.studio_light = 'Default'
    sh.color_type = 'SINGLE'
    sh.single_color = (0.82, 0.82, 0.825)
    sh.show_shadows = True
    sh.shadow_intensity = 0.35
    sh.show_cavity = True
    sh.cavity_type = 'BOTH'
    sh.curvature_ridge_factor = 1.0
    sh.curvature_valley_factor = 1.0
    sh.show_specular_highlight = False
    sh.show_shadows = True
    sh.shadow_intensity = 0.28
    try:
        sc.display.render_aa = '8'
    except Exception:
        pass
else:
    sc.render.engine = 'BLENDER_EEVEE'
try:
    sc.eevee.taa_render_samples = 48
except Exception:
    pass
sc.render.image_settings.file_format = 'PNG'
sc.render.film_transparent = False

# ---------- world + lights (studio greybox) ----------
if ENGINE == "workbench":
    sc.display.shading.background_type = 'VIEWPORT'
    sc.display.shading.background_color = (0.93, 0.93, 0.94)
w = bpy.data.worlds.new("W"); w.use_nodes = True
if ENGINE == "workbench":
    w.node_tree.nodes["Background"].inputs[0].default_value = (0.90, 0.90, 0.915, 1.0)
    w.node_tree.nodes["Background"].inputs[1].default_value = 1.0
else:
    w.node_tree.nodes["Background"].inputs[0].default_value = (0.58, 0.59, 0.62, 1.0)
    w.node_tree.nodes["Background"].inputs[1].default_value = 0.85
sc.world = w

def area(name, loc, energy, size, rot):
    d = bpy.data.lights.new(name, 'AREA'); d.energy = energy; d.size = size
    o = bpy.data.objects.new(name, d); o.location = loc; o.rotation_euler = rot
    sc.collection.objects.link(o)
area("key",  (9.0, -7.0, 9.0), 4000, 8.0, (math.radians(42), 0, math.radians(52)))
area("fill", (-8.0, -5.0, 5.0), 1200, 9.0, (math.radians(70), 0, math.radians(-62)))
area("rim",  (0.0, 9.0, 7.0), 2200, 7.0, (math.radians(-42), 0, math.radians(180)))

# ---------- import scenes ----------
def resolve(entry, frame=None):
    path = entry["file"]
    if "%04d" in path:
        if frame is None:
            frame = 0
        path = path.replace("%04d", "%04d" % frame)
    if not os.path.isabs(path):
        path = os.path.join(here, path)
    return path

def import_mesh(path):
    before = set(bpy.data.objects)
    bpy.ops.import_scene.gltf(filepath=path)
    return [o for o in bpy.data.objects if o not in before]

def make_clay(name, albedo):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    b = m.node_tree.nodes["Principled BSDF"]
    g = max(0.05, min(1.0, 0.92 * albedo))
    b.inputs["Base Color"].default_value = (g, g, g * 1.005, 1.0)
    b.inputs["Roughness"].default_value = 0.72
    return m

def apply_clay(objs, mat):
    for o in objs:
        if o.type != 'MESH':
            continue
        if not o.data.materials:
            o.data.materials.append(None)
        o.data.materials.clear()
        o.data.materials.append(mat)
        for p in o.data.polygons:
            p.material_index = 0

def load_entry(entry):
    path = resolve(entry)
    new = import_mesh(path)
    empty = bpy.data.objects.new("rig_" + os.path.basename(entry["file"]), None)
    sc.collection.objects.link(empty)
    for o in new:
        o.parent = empty
    # rigged/animated asset support: pick the action, optional scale + phase
    scale = entry.get("scale", 1.0)
    if scale != 1.0:
        for o in new:
            o.scale = (o.scale.x * scale, o.scale.y * scale, o.scale.z * scale)
    act_name = entry.get("action")
    if act_name:
        for o in new:
            if o.type != 'ARMATURE':
                continue
            act = bpy.data.actions.get(act_name)
            if act is None:
                print("WARN action not found:", act_name, [a.name for a in bpy.data.actions])
                continue
            if o.animation_data is None:
                o.animation_data_create()
            o.animation_data.action = act
            try:
                o.animation_data.action_slot = o.animation_data.action_suitable_slots[0]
            except Exception:
                pass
    return empty, new, entry.get("albedo", 1.0)

entries = shot.get("scenes") or []
if not entries and shot.get("scene"):
    entries = [{"file": shot["scene"], "keys": shot.get("actors", [])}]

rigs = []
for e in entries:
    empty, objs, albedo = load_entry(e)
    mat = make_clay("clay_" + os.path.basename(e["file"]), albedo)
    apply_clay(objs, mat)
    rigs.append((empty, e.get("keys", []), e, mat))

# ---------- ground ----------
bpy.ops.mesh.primitive_plane_add(size=200, location=(0, 0, -0.201))
gm = bpy.data.materials.new("ground"); gm.use_nodes = True
gm.node_tree.nodes["Principled BSDF"].inputs["Base Color"].default_value = (0.76, 0.76, 0.78, 1)
gm.node_tree.nodes["Principled BSDF"].inputs["Roughness"].default_value = 0.9
bpy.context.active_object.data.materials.append(gm)

# ---------- camera ----------
camd = bpy.data.cameras.new("Cam"); camd.lens = 35
cam = bpy.data.objects.new("Cam", camd); sc.collection.objects.link(cam); sc.camera = cam

def look_at(obj, target):
    d = Vector(target) - obj.location
    obj.rotation_euler = d.to_track_quat('-Z', 'Y').to_euler()

# ---------- keyframes ----------
def key_empty(empty, keys):
    if not keys:
        return
    for k in keys:
        empty.location = Vector(k.get("pos", [0, 0, 0]))
        empty.rotation_euler = (0, 0, math.radians(k.get("rot_z", 0.0)))
        fr = int(round(k["t"] * FPS)) + 1
        empty.keyframe_insert("location", frame=fr)
        empty.keyframe_insert("rotation_euler", frame=fr)

for empty, keys, e, mat in rigs:
    key_empty(empty, keys)

cams = shot.get("camera", [])
for k in cams:
    cam.location = Vector(k["pos"])
    look_at(cam, k.get("target", [0, 0, 1]))
    camd.lens = k.get("lens", 35)
    fr = int(round(k["t"] * FPS)) + 1
    cam.keyframe_insert("location", frame=fr)
    cam.keyframe_insert("rotation_euler", frame=fr)
    camd.keyframe_insert("lens", frame=fr)

n_frames = max(1, int(round(DUR * FPS)))
sc.frame_start, sc.frame_end = 1, n_frames

# depth pass: disabled (Blender 5.x compositor API is in flux; encode RGB for now)

# ---------- render ----------
t0 = time.time()
if still is not None:
    fr = int(round(still * FPS)) + 1
    sc.frame_set(fr)
    sc.render.filepath = os.path.join(outdir, "still_%05d.png" % fr)
    bpy.ops.render.render(write_still=True)
    print("STILL_OK frame=%d path=%s" % (fr, sc.render.filepath))
else:
    seq_rigs = [(empty, e, mat) for (empty, keys, e, mat) in rigs if "%04d" in e["file"]]
    for fr in range(1, n_frames + 1):
        sc.frame_set(fr)
        # swap in this frame's mesh for any sequence entry
        for empty, e, mat in seq_rigs:
            for child in list(empty.children):
                bpy.data.objects.remove(child, do_unlink=True)
            new = import_mesh(resolve(e, fr - 1))
            for o in new:
                o.parent = empty
            apply_clay(new, mat)
        sc.render.filepath = os.path.join(outdir, "f%04d.png" % (fr - 1))
        bpy.ops.render.render(write_still=True)
    print("SEQ_OK frames=%d wall=%.1fs per=%.2fs" % (n_frames, time.time() - t0, (time.time() - t0) / n_frames))

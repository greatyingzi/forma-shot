"""Measure the real stride of one action in a rigged glTF, so translation can be
matched to the animation. Uses the evaluated depsgraph (pose bones otherwise stay
at rest and report zero motion)."""
import bpy, sys, math

argv = sys.argv[sys.argv.index("--") + 1:]
path = argv[0]
want = argv[1] if len(argv) > 1 else "Walk"

bpy.ops.wm.read_factory_settings(use_empty=True)
bpy.ops.import_scene.gltf(filepath=path)
arm = next(o for o in bpy.data.objects if o.type == 'ARMATURE')
if arm.animation_data is None:
    arm.animation_data_create()
act = bpy.data.actions.get(want)
if act is None:
    print("NO_ACTION", want, [a.name for a in bpy.data.actions])
    sys.exit(1)
arm.animation_data.action = act
try:
    slots = arm.animation_data.action_suitable_slots
    if slots:
        arm.animation_data.action_slot = slots[0]
except Exception:
    pass

fps = bpy.context.scene.render.fps
f0, f1 = act.frame_range
cycle_s = (f1 - f0) / fps
bones = [b.name for b in arm.pose.bones]
feet = [b for b in bones if 'Foot' in b and ('Left' in b or 'Right' in b)]
dg = bpy.context.evaluated_depsgraph_get()

rows = []
n = int(round(f1 - f0))
for i in range(n + 1):
    fr = int(round(f0 + i))
    bpy.context.scene.frame_set(fr)
    dg = bpy.context.evaluated_depsgraph_get()
    ev = arm.evaluated_get(dg)
    row = {}
    for f in feet:
        w = ev.matrix_world @ ev.pose.bones[f].head
        row[f] = (w.x, w.y, w.z)
    rows.append(row)

stride = 0.0
for f in feet:
    xs = [r[f][0] for r in rows]
    zs = [r[f][2] for r in rows]
    exc = max(xs) - min(xs)
    stride = max(stride, exc)
    print("FOOT %-28s stride=%.3f m  z-range=%.3f m" % (f, exc, max(zs) - min(zs)))
print("ACTION %s cycle=%.3f s stride=%.3f m -> matched speed %.3f m/s" % (want, cycle_s, stride, stride / cycle_s))

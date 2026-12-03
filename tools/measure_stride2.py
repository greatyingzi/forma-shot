import bpy, sys, math
argv = sys.argv[sys.argv.index("--") + 1:]
path = argv[0]; want = argv[1] if len(argv) > 1 else "Walk"
bpy.ops.wm.read_factory_settings(use_empty=True)
bpy.ops.import_scene.gltf(filepath=path)
arm = next(o for o in bpy.data.objects if o.type == 'ARMATURE')
if arm.animation_data is None: arm.animation_data_create()
act = bpy.data.actions.get(want)
arm.animation_data.action = act
try:
    slots = arm.animation_data.action_suitable_slots
    if slots: arm.animation_data.action_slot = slots[0]
except Exception: pass
fps = bpy.context.scene.render.fps
f0, f1 = act.frame_range
n = int(round(f1 - f0))
bones = [b.name for b in arm.pose.bones]
acc = {b: [] for b in bones}
for i in range(n + 1):
    bpy.context.scene.frame_set(int(round(f0 + i)))
    dg = bpy.context.evaluated_depsgraph_get()
    ev = arm.evaluated_get(dg)
    for b in bones:
        w = ev.matrix_world @ ev.pose.bones[b].head
        acc[b].append((w.x, w.y, w.z))
rows = []
for b, pts in acc.items():
    xs = [p[0] for p in pts]; ys = [p[1] for p in pts]; zs = [p[2] for p in pts]
    rows.append((max(xs)-min(xs), max(ys)-min(ys), max(zs)-min(zs), b))
rows.sort(reverse=True)
print("CYCLE_FRAMES %.1f fps %d seconds %.3f" % (f1-f0, fps, (f1-f0)/fps))
for r in rows[:6]:
    print("BONE %-32s dx=%.3f dy=%.3f dz=%.3f" % (r[3], r[0], r[1], r[2]))

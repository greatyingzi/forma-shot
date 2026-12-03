import bpy, sys, math
argv = sys.argv[sys.argv.index("--") + 1:]
path = argv[0]; want = argv[1] if len(argv) > 1 else "Walk"
bpy.ops.wm.read_factory_settings(use_empty=True)
bpy.ops.import_scene.gltf(filepath=path)
arm = next(o for o in bpy.data.objects if o.type == 'ARMATURE')
if arm.animation_data is None: arm.animation_data_create()
arm.animation_data.action = bpy.data.actions.get(want)
try:
    slots = arm.animation_data.action_suitable_slots
    if slots: arm.animation_data.action_slot = slots[0]
except Exception: pass
fps = bpy.context.scene.render.fps
f0, f1 = arm.animation_data.action.frame_range
n = int(round(f1 - f0))
L = "mixamorig:LeftFoot"; Rt = "mixamorig:RightFoot"
best = 0.0
scale = arm.matrix_world.to_scale().x
for i in range(n + 1):
    bpy.context.scene.frame_set(int(round(f0 + i)))
    dg = bpy.context.evaluated_depsgraph_get()
    ev = arm.evaluated_get(dg)
    a = ev.pose.bones[L].head
    b = ev.pose.bones[Rt].head
    sep = (a - b).length * scale
    best = max(best, sep)
cycle_s = (f1 - f0) / fps
print("MAX_FOOT_SEPARATION %.3f m  (armature scale %.4f)" % (best, scale))
print("CYCLE %.3f s -> implied speed %.3f m/s" % (cycle_s, best / cycle_s))

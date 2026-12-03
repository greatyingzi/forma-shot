#!/usr/bin/env python3
"""Generate a per-frame walk-cycle pose sequence for the father mannequin.

forma has no skeleton, so motion is produced by re-emitting the rigid-segment
figure with new joint angles for every frame: hip swing, knee bend, ankle, arm
counter-swing, torso lean and a vertical bob. Each frame becomes its own GLB,
which forma-shot plays back through a "%04d" file sequence.

  python3 tools/gen_walk_poses.py --frames 96 --out examples/poses/walk
"""
import argparse, math, os, subprocess, sys

FORM = "target/release/forma"

def limb(start, length, ang):
    a = math.radians(ang)
    return (start[0], start[1] + length * math.sin(a), start[2] - length * math.cos(a))

def inv_pivot(cx, cy, cz, deg):
    """forma's | rot() pivots about the world origin."""
    t = math.radians(deg)
    c, s = math.cos(t), math.sin(t)
    return (cx, cy * c + cz * s, -cy * s + cz * c)

def f(v):
    return ("%.3f" % v).rstrip("0").rstrip(".")

def emit_pose(path, p, bob, lean):
    """p is the gait phase 0..1."""
    ph = 2 * math.pi * p
    hipA = 26 * math.sin(ph)
    hipB = 26 * math.sin(ph + math.pi)
    kneeA = -6 - 48 * max(0.0, math.sin(ph + math.pi * 0.55)) ** 1.4
    kneeB = -6 - 48 * max(0.0, math.sin(ph + math.pi * 1.55)) ** 1.4
    armA = -22 * math.sin(ph)
    armB = -22 * math.sin(ph + math.pi)
    elbowA = -14 - 18 * max(0.0, math.sin(ph))
    elbowB = -14 - 18 * max(0.0, math.sin(ph + math.pi))

    hipZ, shoulderZ, L1, L2 = 0.93, 1.36, 0.43, 0.42
    W, T = 0.34, 0.21
    lines = []
    lines.append("f_pelvis = box(0.30,0.19,0.18, at=(0,0,%s)) | bevel(\"all\",0.03,segs=2)" % f(hipZ - 0.09 + bob))
    lines.append("f_torso = box(%s,%s,%s, at=(0,0,%s)) | bevel(\"all\",0.05,segs=3)" % (f(W), f(T), f(shoulderZ - hipZ + 0.10), f(hipZ + (shoulderZ - hipZ + 0.10) * 0.5 + bob)))
    lines.append("f_coat = box(0.36,0.235,0.17, at=(0,0,%s)) | bevel(\"all\",0.03,segs=2)" % f(hipZ + 0.03 + bob))
    lines.append("f_neck = cyl(0.045,0.10,segs=16, at=(0,0,%s))" % f(shoulderZ + 0.05 + bob))
    headZ = shoulderZ + 0.05 + 0.13 + bob
    lines.append("f_head = sphere(0.108, at=(0,%s,%s))" % (f(-0.02), f(headZ)))
    lines.append("f_jaw = box(0.11,0.13,0.07, at=(0,%s,%s)) | bevel(\"all\",0.02,segs=2)" % (f(-0.05), f(headZ - 0.07)))
    lines.append("f_hair = sphere(0.112, at=(0,%s,%s)) | cut(box(0.3,0.3,0.16, at=(0,0,%s)))" % (f(-0.01), f(headZ + 0.02), f(headZ + 0.14)))
    lines.append("f_shA = sphere(0.078, at=(0.18,0,%s))" % f(shoulderZ + bob))
    lines.append("f_shB = sphere(0.078, at=(-0.18,0,%s))" % f(shoulderZ + bob))

    for side, hx, tA, kA in (("A", 0.10, hipA, kneeA), ("B", -0.10, hipB, kneeB)):
        hip = (hx, 0.0, hipZ + bob)
        knee = limb(hip, L1, tA)
        ankle = limb(knee, L2, tA + kA)
        mid1 = ((hip[0] + knee[0]) / 2, (hip[1] + knee[1]) / 2, (hip[2] + knee[2]) / 2)
        mid2 = ((knee[0] + ankle[0]) / 2, (knee[1] + ankle[1]) / 2, (knee[2] + ankle[2]) / 2)
        a1 = inv_pivot(mid1[0], mid1[1], mid1[2], tA)
        a2 = inv_pivot(mid2[0], mid2[1], mid2[2], tA + kA)
        lines.append("f_thigh%s = cyl(0.075,%s,segs=18, at=(%s,%s,%s)) | rot(%s,0,0)" % (side, f(L1), f(a1[0]), f(a1[1]), f(a1[2]), f(tA)))
        lines.append("f_knee%s = sphere(0.072, at=(%s,%s,%s))" % (side, f(knee[0]), f(knee[1]), f(knee[2])))
        lines.append("f_shin%s = cyl(0.058,%s,segs=18, at=(%s,%s,%s)) | rot(%s,0,0)" % (side, f(L2), f(a2[0]), f(a2[1]), f(a2[2]), f(tA + kA)))
        lines.append("f_foot%s = box(0.095,0.25,0.07, at=(%s,%s,%s)) | bevel(\"all\",0.02,segs=2)" % (side, f(ankle[0]), f(ankle[1] + 0.05), f(ankle[2] + 0.02)))
        # arm
        sx = 0.215 if side == "A" else -0.215
        aA, eA = (armA, elbowA) if side == "A" else (armB, elbowB)
        sh = (sx, 0.0, shoulderZ - 0.02 + bob)
        el = limb(sh, 0.30, aA)
        wr = limb(el, 0.26, aA + eA)
        m1 = ((sh[0] + el[0]) / 2, (sh[1] + el[1]) / 2, (sh[2] + el[2]) / 2)
        m2 = ((el[0] + wr[0]) / 2, (el[1] + wr[1]) / 2, (el[2] + wr[2]) / 2)
        b1 = inv_pivot(m1[0], m1[1], m1[2], aA)
        b2 = inv_pivot(m2[0], m2[1], m2[2], aA + eA)
        lines.append("f_uarm%s = cyl(0.052,0.30,segs=16, at=(%s,%s,%s)) | rot(%s,0,0)" % (side, f(b1[0]), f(b1[1]), f(b1[2]), f(aA)))
        lines.append("f_elbow%s = sphere(0.056, at=(%s,%s,%s))" % (side, f(el[0]), f(el[1]), f(el[2])))
        lines.append("f_farm%s = cyl(0.044,0.26,segs=16, at=(%s,%s,%s)) | rot(%s,0,0)" % (side, f(b2[0]), f(b2[1]), f(b2[2]), f(aA + eA)))
        lines.append("f_hand%s = box(0.062,0.10,0.12, at=(%s,%s,%s)) | bevel(\"all\",0.02,segs=2)" % (side, f(wr[0]), f(wr[1]), f(wr[2] - 0.05)))
        if side == "A":
            lines.append("f_bag = box(0.26,0.12,0.22, at=(%s,%s,%s)) | bevel(\"all\",0.03,segs=3)" % (f(wr[0]), f(wr[1]), f(wr[2] - 0.20)))
    names = [l.split(" = ")[0] for l in lines]
    fusion = "father = " + names[0] + "".join(" | add(%s)" % n for n in names[1:])
    fusion += " | move(0,0,%s)" % f(-0.0 - bob - 0.118 + bob)  # keep feet on ground
    open(path, "w").write("\n".join(lines) + "\n" + fusion + "\n")

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--frames", type=int, default=96)
    ap.add_argument("--out", default="examples/poses/walk")
    ap.add_argument("--stride", type=float, default=1.0, help="gait cycles per second")
    args = ap.parse_args()
    outdir = os.path.dirname(args.out) or "."
    os.makedirs(outdir, exist_ok=True)
    for i in range(args.frames):
        p = (i / float(args.frames)) * args.stride
        bob = 0.02 * math.cos(4 * math.pi * p)
        emit_pose("%s_%04d.forma" % (args.out, i), p, bob, 3.0)
        glb = "%s_%04d.glb" % (args.out, i)
        r = subprocess.run([FORM, "eval", "--no-strict", "--out", glb, "%s_%04d.forma" % (args.out, i)],
                           capture_output=True, text=True)
        if r.returncode != 0:
            print("FAIL", i, r.stderr[-300:]); sys.exit(1)
    print("POSES_OK frames=%d" % args.frames)

if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""Keyframed humanoid rig + per-frame mesh emission for forma.

forma has no skeleton, so this tool is the skeleton: joint angles come from a
keyframe table (degrees, cycle phase 0..1), are interpolated with a smoothstep
ease, converted to joint positions by forward kinematics, and baked into one
forma file per frame.

Control surface (all optional, all in degrees):

    {
      "duration": 4.0, "fps": 24, "cycles": 2.0,
      "height": 1.72,
      "joints": {
        "hip.L":  [[0.0, 22], [0.30, 0], [0.50, -18], [0.65, -8], [0.85, 15], [1.0, 22]],
        "knee.L": [[0.0, -4], [0.15, -10], [0.50, -12], [0.65, -55], [0.85, -20], [1.0, -4]],
        ...
      },
      "ground_lock": true
    }

Joint names: hip.L/R, knee.L/R, ankle.L/R, shoulder.L/R, elbow.L/R,
spine, chest, neck (positive = forward / toe-up where applicable).

  python3 tools/rig_pose.py --out examples/poses/walk --frames 96
  python3 tools/rig_pose.py --poses my_shoot.json --out examples/poses/shoot
"""
import argparse, json, math, os, subprocess, sys

FORM = os.environ.get("FORMA_BIN", "target/release/forma")

# ---------- default walk cycle (one full stride) ----------
DEFAULT = {
    "duration": 4.0,
    "fps": 24,
    "cycles": 2.0,
    "height": 1.72,
    "ground_lock": True,
    "joints": {
        # left leg: heel strike -> foot flat -> mid stance -> toe off -> swing
        "hip.L":   [[0.00, 22], [0.30, 1], [0.50, -17], [0.62, -10], [0.82, 16], [1.00, 22]],
        "knee.L":  [[0.00, -5], [0.12, -12], [0.30, -5], [0.50, -14], [0.65, -58], [0.82, -26], [1.00, -5]],
        "ankle.L": [[0.00, 10], [0.12, 0], [0.30, 2], [0.50, -18], [0.62, -8], [0.82, 6], [1.00, 10]],
        # right leg is the same cycle shifted half a stride
        "hip.R":   [[0.00, -17], [0.12, -10], [0.32, 16], [0.50, 22], [0.80, 1], [1.00, -17]],
        "knee.R":  [[0.00, -14], [0.15, -58], [0.32, -26], [0.50, -5], [0.62, -12], [0.80, -5], [1.00, -14]],
        "ankle.R": [[0.00, -18], [0.12, -8], [0.32, 6], [0.50, 10], [0.62, 0], [0.80, 2], [1.00, -18]],
        # arms swing opposite to the legs
        "shoulder.L": [[0.00, -26], [0.50, 26], [1.00, -26]],
        "elbow.L":    [[0.00, 18], [0.50, 44], [1.00, 18]],
        "shoulder.R": [[0.00, 26], [0.50, -26], [1.00, 26]],
        "elbow.R":    [[0.00, 44], [0.50, 18], [1.00, 44]],
        "spine":      [[0.00, 3], [0.25, 4], [0.50, 3], [0.75, 4], [1.00, 3]],
        "chest":      [[0.00, -1], [0.5, -2], [1.00, -1]],
    },
}

# ---------- geometry (tapered limbs, 1.72 m reference) ----------
def lerp(a, b, t):
    return a + (b - a) * t

def sample(keys, phase):
    """Piecewise smoothstep interpolation of a keyframe table."""
    p = phase % 1.0
    for i in range(len(keys) - 1):
        t0, v0 = keys[i]
        t1, v1 = keys[i + 1]
        if t0 <= p <= t1:
            u = 0.0 if t1 == t0 else (p - t0) / (t1 - t0)
            u = u * u * (3 - 2 * u)
            return lerp(v0, v1, u)
    return keys[-1][1]

def f(v):
    s = "%.4f" % v
    return s.rstrip("0").rstrip(".")

def inv_pivot(cx, cy, cz, deg):
    """forma's | rot() pivots about the world origin: place at R^-1 * centre."""
    t = math.radians(deg)
    c, s = math.cos(t), math.sin(t)
    return (cx, cy * c + cz * s, -cy * s + cz * c)

def limb_end(start, length, deg):
    a = math.radians(deg)
    return (start[0], start[1] + length * math.sin(a), start[2] - length * math.cos(a))

def build_pose(angles, scale, ground_lock=True):
    """Return (forma_text, lowest_foot_z) for one pose."""
    hipZ, shoulderZ = 0.93 * scale, 1.36 * scale
    L1, L2 = 0.43 * scale, 0.42 * scale
    P = []
    lowest = 1e9
    feet = {}
    for side, hx in (("L", 0.10 * scale), ("R", -0.10 * scale)):
        tA = angles["hip." + side]
        kA = angles["knee." + side]
        aA = angles["ankle." + side]
        hip = (hx, 0.0, hipZ)
        knee = limb_end(hip, L1, tA)
        ankle = limb_end(knee, L2, tA + kA)
        mid1 = tuple((hip[i] + knee[i]) / 2 for i in range(3))
        mid2 = tuple((knee[i] + ankle[i]) / 2 for i in range(3))
        p1 = inv_pivot(*mid1, tA)
        p2 = inv_pivot(*mid2, tA + kA)
        P.append("thigh_%s = cone(%s,%s,%s, at=(%s,%s,%s)) | rot(%s,0,0)" % (
            side, f(0.076 * scale), f(0.058 * scale), f(L1), f(p1[0]), f(p1[1]), f(p1[2]), f(tA)))
        P.append("knee_%s = sphere(%s, at=(%s,%s,%s))" % (side, f(0.076 * scale), f(knee[0]), f(knee[1]), f(knee[2])))
        P.append("calf_%s = cone(%s,%s,%s, at=(%s,%s,%s)) | rot(%s,0,0)" % (
            side, f(0.055 * scale), f(0.034 * scale), f(L2), f(p2[0]), f(p2[1]), f(p2[2]), f(tA + kA)))
        # foot: ankle joint drives it; toe is offset forward
        footDeg = -(tA + kA) + aA
        fp = inv_pivot(ankle[0], ankle[1], ankle[2], 0)
        P.append("ankle_%s = sphere(%s, at=(%s,%s,%s))" % (side, f(0.05 * scale), f(ankle[0]), f(ankle[1]), f(ankle[2])))
        toe = limb_end((ankle[0], ankle[1], ankle[2] - 0.055 * scale), 0.20 * scale, 90 + footDeg)
        P.append("foot_%s = box(%s,%s,%s, at=(%s,%s,%s)) | bevel(\"all\",%s,segs=2)" % (
            side, f(0.088 * scale), f(0.24 * scale), f(0.062 * scale),
            f((ankle[0] + toe[0]) / 2), f((ankle[1] + toe[1]) / 2), f((ankle[2] + toe[2]) / 2 - 0.045 * scale),
            f(0.015 * scale)))
        feet[side] = (ankle, toe)
        lowest = min(lowest, ankle[2] - 0.075 * scale)

    # torso
    spineDeg = angles.get("spine", 0.0)
    chestDeg = angles.get("chest", 0.0)
    P.append("pelvis = box(%s,%s,%s, at=(0,0,%s)) | bevel(\"all\",%s,segs=3)" % (
        f(0.315 * scale), f(0.205 * scale), f(0.20 * scale), f(hipZ - 0.02 * scale), f(0.035 * scale)))
    torsoH = shoulderZ - hipZ
    tp = inv_pivot(0.0, 0.0, hipZ + torsoH * 0.5, spineDeg)
    P.append("torso = cone(%s,%s,%s, at=(%s,%s,%s)) | rot(%s,0,0)" % (
        f(0.30 * scale), f(0.36 * scale), f(torsoH), f(tp[0]), f(tp[1]), f(tp[2]), f(spineDeg)))
    cp = inv_pivot(0.0, 0.0, shoulderZ - 0.05 * scale, chestDeg)
    P.append("chest_box = box(%s,%s,%s, at=(%s,%s,%s)) | bevel(\"all\",%s,segs=3)" % (
        f(0.38 * scale), f(0.22 * scale), f(0.20 * scale), f(cp[0]), f(cp[1]), f(cp[2]), f(0.05 * scale)))
    # shoulders + arms
    for side, sx, sgn in (("L", 0.205 * scale, 1), ("R", -0.205 * scale, -1)):
        shDeg = angles["shoulder." + side]
        elDeg = angles["elbow." + side]
        P.append("shoulder_%s = sphere(%s, at=(%s,%s,%s))" % (side, f(0.075 * scale), f(sx), "0", f(shoulderZ)))
        sh = (sx, 0.0, shoulderZ - 0.02 * scale)
        el = limb_end(sh, 0.30 * scale, shDeg)
        wr = limb_end(el, 0.26 * scale, shDeg + elDeg)
        m1 = tuple((sh[i] + el[i]) / 2 for i in range(3))
        m2 = tuple((el[i] + wr[i]) / 2 for i in range(3))
        q1 = inv_pivot(*m1, shDeg)
        q2 = inv_pivot(*m2, shDeg + elDeg)
        P.append("uarm_%s = cone(%s,%s,%s, at=(%s,%s,%s)) | rot(%s,0,0)" % (
            side, f(0.046 * scale), f(0.038 * scale), f(0.30 * scale), f(q1[0]), f(q1[1]), f(q1[2]), f(shDeg)))
        P.append("elbow_%s = sphere(%s, at=(%s,%s,%s))" % (side, f(0.05 * scale), f(el[0]), f(el[1]), f(el[2])))
        P.append("farm_%s = cone(%s,%s,%s, at=(%s,%s,%s)) | rot(%s,0,0)" % (
            side, f(0.038 * scale), f(0.030 * scale), f(0.26 * scale), f(q2[0]), f(q2[1]), f(q2[2]), f(shDeg + elDeg)))
        P.append("hand_%s = box(%s,%s,%s, at=(%s,%s,%s)) | bevel(\"all\",%s,segs=2)" % (
            side, f(0.055 * scale), f(0.10 * scale), f(0.13 * scale), f(wr[0]), f(wr[1]), f(wr[2] - 0.045 * scale), f(0.018 * scale)))
    # head
    neckZ = shoulderZ + 0.05 * scale
    P.append("neck = cyl(%s,%s,segs=16, at=(0,0,%s))" % (f(0.048 * scale), f(0.09 * scale), f(neckZ)))
    headZ = neckZ + 0.115 * scale
    P.append("head = sphere(%s, at=(0,%s,%s))" % (f(0.108 * scale), f(-0.012 * scale), f(headZ)))
    P.append("jaw = box(%s,%s,%s, at=(0,%s,%s)) | bevel(\"all\",%s,segs=2)" % (
        f(0.105 * scale), f(0.115 * scale), f(0.075 * scale), f(-0.035 * scale), f(headZ - 0.075 * scale), f(0.02 * scale)))
    P.append("nose = box(%s,%s,%s, at=(0,%s,%s))" % (f(0.03 * scale), f(0.035 * scale), f(0.03 * scale), f(-0.115 * scale), f(headZ - 0.01 * scale)))
    P.append("hair = sphere(%s, at=(0,%s,%s)) | cut(box(%s,%s,%s, at=(0,0,%s)))" % (
        f(0.108 * scale), f(0.006 * scale), f(headZ + 0.022 * scale),
        f(0.3 * scale), f(0.3 * scale), f(0.14 * scale), f(headZ + 0.13 * scale)))

    names = [l.split(" = ")[0] for l in P]
    fusion = "body = " + names[0] + "".join(" | add(%s)" % n for n in names[1:])
    if ground_lock:
        shift = -lowest
        fusion += " | move(0,0,%s)" % f(shift)
    return "\n".join(P) + "\n" + fusion + "\n"

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--poses", help="pose sheet json (overrides the default walk)")
    ap.add_argument("--out", default="examples/poses/walk")
    ap.add_argument("--frames", type=int, default=0)
    ap.add_argument("--stride", type=float, default=1.0, help="metres per gait cycle (for logging)")
    args = ap.parse_args()

    cfg = dict(DEFAULT)
    if args.poses:
        with open(args.poses) as fh:
            user = json.load(fh)
        cfg.update({k: v for k, v in user.items() if k != "joints"})
        cfg["joints"] = dict(DEFAULT["joints"])
        cfg["joints"].update(user.get("joints", {}))

    fps = cfg.get("fps", 24)
    duration = cfg.get("duration", 4.0)
    cycles = cfg.get("cycles", 1.0)
    scale = cfg.get("height", 1.72) / 1.72
    n = args.frames or int(round(duration * fps))
    outdir = os.path.dirname(args.out) or "."
    os.makedirs(outdir, exist_ok=True)

    for i in range(n):
        phase = (i / float(n)) * cycles
        angles = {k: sample(v, phase) for k, v in cfg["joints"].items()}
        txt = build_pose(angles, scale, cfg.get("ground_lock", True))
        fpath = "%s_%04d.forma" % (args.out, i)
        with open(fpath, "w") as fh:
            fh.write(txt)
        glb = "%s_%04d.glb" % (args.out, i)
        r = subprocess.run([FORM, "eval", "--no-strict", "--out", glb, fpath], capture_output=True, text=True)
        if r.returncode != 0:
            print("FAIL frame", i)
            print(r.stderr[-400:])
            print(r.stdout[-400:])
            sys.exit(1)
    print("POSES_OK frames=%d cycles=%.1f" % (n, cycles))

if __name__ == "__main__":
    main()

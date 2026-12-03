#!/usr/bin/env python3
"""Generic motion framework: one gait generator, any body plan.

No IK, no skinning, no per-joint authoring. A body plan declares its limb chains
and a gait declares phase offsets + amplitudes; the generator turns those into
per-frame geometry. Coarse motion is enough — the output is a structure
reference for video generation, not animation for viewing.

  python3 tools/gait.py --plan biped   --gait walk --frames 24 --out /tmp/g/biped_walk
  python3 tools/gait.py --plan quadruped --gait trot --frames 24 --out /tmp/g/dog_trot
  python3 tools/gait.py --plan avian   --gait idle --frames 12 --out /tmp/g/bird_idle
"""
import argparse, json, math, os, subprocess, sys

FORM = os.environ.get("FORMA_BIN", "target/release/forma")

# ---------------------------------------------------------------- body plans
# limb: name, base (x, y, z), segments [(len, r0, r1)], phase, is_arm
PLANS = {
    "biped": {
        "height": 1.72,
        "trunk": {"pelvis": (0.315, 0.205, 0.20, 0.93),
                  "abdomen": (0.29, 0.19, 0.26, 1.10),
                  "chest": (0.345, 0.215, 0.28, 1.30),
                  "neck": (0.048, 0.09, 1.395),
                  "head": (0.108, 1.50)},
        "limbs": [
            {"id": "leg.L", "base": (0.10, 0.0, 0.93), "phase": 0.00,
             "segments": [(0.43, 0.076, 0.058), (0.42, 0.055, 0.034)], "kind": "leg"},
            {"id": "leg.R", "base": (-0.10, 0.0, 0.93), "phase": 0.50,
             "segments": [(0.43, 0.076, 0.058), (0.42, 0.055, 0.034)], "kind": "leg"},
            {"id": "arm.L", "base": (0.205, 0.0, 1.34), "phase": 0.50,
             "segments": [(0.30, 0.046, 0.038), (0.26, 0.038, 0.030)], "kind": "arm"},
            {"id": "arm.R", "base": (-0.205, 0.0, 1.34), "phase": 0.00,
             "segments": [(0.30, 0.046, 0.038), (0.26, 0.038, 0.030)], "kind": "arm"},
        ],
        "gaits": {
            "walk": {"amp": 23, "knee": 52, "freq": 1.55, "bob": 0.018, "arm": 20},
            "run":  {"amp": 38, "knee": 78, "freq": 2.6,  "bob": 0.045, "arm": 34},
            "idle": {"amp": 2,  "knee": 6,  "freq": 0.9,  "bob": 0.006, "arm": 3},
        },
        "foot": (0.088, 0.24, 0.062),
    },
    "quadruped": {
        "height": 0.55,
        "trunk": {"body": (0.72, 0.20, 0.24, 0.42, 0.0),
                  "chest": (0.26, 0.19, 0.22, 0.44, 0.34),
                  "neck": (0.14, 0.13, 0.14, 0.50, 0.46),
                  "head": (0.095, 0.58, 0.56),
                  "head_x": 0.30},
        "limbs": [
            {"id": "fl", "base": (0.26, 0.10, 0.40), "phase": 0.00,
             "segments": [(0.20, 0.045, 0.038), (0.20, 0.037, 0.030)], "kind": "leg"},
            {"id": "fr", "base": (0.26, -0.10, 0.40), "phase": 0.50,
             "segments": [(0.20, 0.045, 0.038), (0.20, 0.037, 0.030)], "kind": "leg"},
            {"id": "hl", "base": (-0.24, 0.10, 0.40), "phase": 0.50,
             "segments": [(0.21, 0.052, 0.040), (0.20, 0.038, 0.030)], "kind": "leg"},
            {"id": "hr", "base": (-0.24, -0.10, 0.40), "phase": 0.00,
             "segments": [(0.21, 0.052, 0.040), (0.20, 0.038, 0.030)], "kind": "leg"},
        ],
        "gaits": {
            "walk": {"amp": 16, "knee": 34, "freq": 2.0, "bob": 0.010, "arm": 0},
            "trot": {"amp": 24, "knee": 46, "freq": 3.0, "bob": 0.022, "arm": 0},
            "idle": {"amp": 2,  "knee": 5,  "freq": 0.8, "bob": 0.004, "arm": 0},
        },
        "foot": (0.07, 0.10, 0.05),
    },
    "avian": {
        "height": 0.32,
        "trunk": {"body": (0.26, 0.15, 0.16, 0.22, 0.0),
                  "neck": (0.08, 0.06, 0.10, 0.30, 0.14),
                  "head": (0.06, 0.37, 0.17),
                  "head_x": 0.11},
        "limbs": [
            {"id": "leg.L", "base": (0.04, 0.0, 0.18), "phase": 0.00,
             "segments": [(0.09, 0.018, 0.014), (0.09, 0.014, 0.010)], "kind": "leg"},
            {"id": "leg.R", "base": (-0.04, 0.0, 0.18), "phase": 0.50,
             "segments": [(0.09, 0.018, 0.014), (0.09, 0.014, 0.010)], "kind": "leg"},
            {"id": "wing.L", "base": (0.06, 0.0, 0.26), "phase": 0.00,
             "segments": [(0.16, 0.06, 0.016)], "kind": "wing"},
            {"id": "wing.R", "base": (-0.06, 0.0, 0.26), "phase": 0.50,
             "segments": [(0.16, 0.06, 0.016)], "kind": "wing"},
        ],
        "gaits": {
            "idle": {"amp": 3, "knee": 8,  "freq": 1.0, "bob": 0.004, "arm": 0},
            "walk": {"amp": 14, "knee": 26, "freq": 2.2, "bob": 0.010, "arm": 0},
            "fly":  {"amp": 6,  "knee": 10, "freq": 3.0, "bob": 0.02, "arm": 55},
        },
        "foot": (0.03, 0.06, 0.02),
    },
}

def f(v):
    s = "%.4f" % v
    return s.rstrip("0").rstrip(".") or "0"

def inv_pivot(cx, cy, cz, deg):
    t = math.radians(deg)
    c, s = math.cos(t), math.sin(t)
    return (cx, cy * c + cz * s, -cy * s + cz * c)

def limb_end(start, length, deg):
    a = math.radians(deg)
    return (start[0], start[1] + length * math.sin(a), start[2] - length * math.cos(a))

def gait_angles(g, p, phase):
    """Angle of the first segment and the knee bend at cycle phase p."""
    w = 2.0 * math.pi * (p + phase)
    swing = g["amp"] * math.sin(w)
    # knee flexes during the swing half of the cycle
    knee = -g["knee"] * max(0.0, math.sin(w + math.pi * 0.5)) ** 1.3
    return swing, knee

def build(plan_name, gait_name, p):
    plan = PLANS[plan_name]
    g = plan["gaits"][gait_name]
    parts = []
    lowest = 1e9

    tr = plan["trunk"]
    if "pelvis" in tr:  # biped trunk
        w, d, h, z = tr["pelvis"]
        parts.append("pelvis = box(%s,%s,%s, at=(0,0,%s)) | bevel(%s,0.03,segs=2)" % (f(w), f(d), f(h), f(z), '"all"'))
        w, d, h, z = tr["abdomen"]
        parts.append("abdomen = box(%s,%s,%s, at=(0,0,%s)) | bevel(%s,0.03,segs=2)" % (f(w), f(d), f(h), f(z), '"all"'))
        w, d, h, z = tr["chest"]
        parts.append("chest = box(%s,%s,%s, at=(0,0,%s)) | bevel(%s,0.04,segs=3)" % (f(w), f(d), f(h), f(z), '"all"'))
        r, h, zn = tr["neck"]
        parts.append("neck = cyl(%s,%s,segs=14, at=(0,0,%s))" % (f(r), f(h), f(zn)))
    else:  # quadruped / avian trunk: every box carries its own forward offset
        w, d, h, z, bx = tr["body"]
        parts.append("body = box(%s,%s,%s, at=(%s,0,%s)) | bevel(%s,0.04,segs=3)" % (f(w), f(d), f(h), f(bx), f(z), '"all"'))
        if "chest" in tr:
            w, d, h, z, cx = tr["chest"]
            parts.append("chestb = box(%s,%s,%s, at=(%s,0,%s)) | bevel(%s,0.03,segs=2)" % (f(w), f(d), f(h), f(cx), f(z), '"all"'))
        if "neck" in tr:
            w, d, h, z, nx = tr["neck"]
            parts.append("neckb = box(%s,%s,%s, at=(%s,0,%s)) | bevel(%s,0.02,segs=2)" % (f(w), f(d), f(h), f(nx), f(z), '"all"'))

    # head
    hd = tr["head"]
    r, z = hd[0], hd[1]
    head_x = 0.0 if plan_name == "biped" else hd[2]
    parts.append("head = sphere(%s, at=(%s,0,%s))" % (f(r), f(head_x), f(z)))

    # limbs
    for lb in plan["limbs"]:
        if lb["kind"] == "wing":
            ang = g["arm"] * math.sin(2 * math.pi * (p + lb["phase"]))
            base = lb["base"]
            L, r0, r1 = lb["segments"][0]
            sign = 1 if base[0] > 0 else -1
            mid = (base[0] + sign * L * 0.5, base[1], base[2] + L * 0.25 * math.sin(math.radians(ang)))
            parts.append("wing = cone(%s,%s,%s, at=(%s,%s,%s)) | rot(0,0,%s)" % (
                f(r0), f(r1), f(L), f(mid[0]), f(mid[1]), f(mid[2]), f(sign * 90)))
            continue
        swing, knee = gait_angles(g, p, lb["phase"])
        if lb["kind"] == "arm":
            swing = -swing * (g["arm"] / max(1e-6, g["amp"])) if g["amp"] else 0.0
            knee = -12.0 + knee * 0.25
        start = lb["base"]
        cur = start
        total = 0.0
        for si, (L, r0, r1) in enumerate(lb["segments"]):
            a = swing if si == 0 else swing + knee
            end = limb_end(cur, L, a)
            mid = ((cur[0] + end[0]) / 2, (cur[1] + end[1]) / 2, (cur[2] + end[2]) / 2)
            q = inv_pivot(mid[0], mid[1], mid[2], a)
            parts.append("seg_%s_%d = cone(%s,%s,%s, at=(%s,%s,%s)) | rot(%s,0,0)" % (
                lb["id"].replace(".", "_"), si, f(r0), f(r1), f(L), f(q[0]), f(q[1]), f(q[2]), f(a)))
            cur = end
            total += L
        lowest = min(lowest, cur[2] - plan["foot"][2])
        fw, fd, fh = plan["foot"]
        parts.append("foot_%s = box(%s,%s,%s, at=(%s,%s,%s)) | bevel(%s,0.012,segs=2)" % (
            lb["id"].replace(".", "_"), f(fw), f(fd), f(fh),
            f(cur[0]), f(cur[1] + fd * 0.22), f(cur[2] - fh * 0.5), '"all"'))

    bob = g["bob"] * math.cos(4.0 * math.pi * p)
    names = [l.split(" = ")[0] for l in parts]
    body = names[0] + "".join(" | add(%s)" % n for n in names[1:])
    body += " | move(0,0,%s)" % f(-(lowest) - bob + bob)
    return "\n".join(parts) + "\nobj = " + body + "\n"

def stride_of(plan_name, gait_name):
    plan = PLANS[plan_name]
    g = plan["gaits"][gait_name]
    leg = max(lb["segments"][0][0] + (lb["segments"][1][0] if len(lb["segments"]) > 1 else 0)
              for lb in plan["limbs"] if lb["kind"] == "leg")
    return 2.0 * leg * math.sin(math.radians(g["amp"]))

def render_timeline(tl, frames, out_prefix):
    plan_name = tl["plan"]
    plan = PLANS[plan_name]
    fps = tl.get("fps", 24)
    start = tl.get("start", [0.0, 0.0, 0.0])
    heading = tl.get("heading", 0.0)
    segs = tl["segments"]
    px, py_, pz = start
    phase = 0.0
    speed = 0.0
    outdir = os.path.dirname(out_prefix) or "."
    os.makedirs(outdir, exist_ok=True)

    def seg_at(t):
        for s in segs:
            if t <= s["to"]:
                return s
        return segs[-1]

    total = segs[-1]["to"]
    for i in range(frames):
        t = i / float(fps)
        s = seg_at(t)
        target_v = s.get("speed", 0.0)
        turn = s.get("turn", 0.0)          # degrees over this segment
        seg_len = max(1e-6, s["to"] - (segs[segs.index(s) - 1]["to"] if segs.index(s) > 0 else 0.0))
        turn_rate = turn / seg_len
        # smooth speed towards the segment target (0.35 s ramp) -> no sudden stops
        speed += (target_v - speed) * min(1.0, (1.0 / fps) / 0.35)
        heading += turn_rate / fps
        gait_name = s.get("gait", "walk")
        stride = stride_of(plan_name, gait_name) or 1e-6
        freq = speed / stride if speed > 1e-4 else plan["gaits"][gait_name]["freq"] * 0.35
        phase += freq / fps
        ref = max(0.15, min(1.0, speed / max(1e-6, stride * plan["gaits"][gait_name]["freq"])))
        # scale amplitude with speed so a slow stop actually stops the legs
        saved = plan["gaits"][gait_name]["amp"]
        plan["gaits"][gait_name]["amp"] = saved * ref
        txt = build(plan_name, gait_name, phase)
        plan["gaits"][gait_name]["amp"] = saved
        rad = math.radians(heading)
        px += math.sin(rad) * speed / fps
        py_ += math.cos(rad) * speed / fps
        # Emit each part with the world transform baked in and skip the union:
        # a z-buffered renderer is happy with overlapping parts, and skipping the
        # boolean pass is what makes per-frame regeneration cheap.
        lines = [l for l in txt.split("\n") if l.strip() and not l.startswith("obj = ")]
        body = "\n".join(l + " | rot(0,0,%s) | move(%s,%s,%s)" % (f(heading), f(px), f(py_), f(pz))
                          for l in lines if " = " in l) + "\n"
        fp = "%s_%04d.forma" % (out_prefix, i)
        open(fp, "w").write(body)
        glb = "%s_%04d.glb" % (out_prefix, i)
        r = subprocess.run([FORM, "eval", "--no-strict", "--out", glb, fp], capture_output=True, text=True)
        if r.returncode != 0:
            print("FAIL", i, (r.stdout or r.stderr)[-300:]); sys.exit(1)
    print("TIMELINE_OK frames=%d plan=%s dist=%.2fm" % (frames, plan_name, math.hypot(px - start[0], py_ - start[1])))

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--plan", choices=list(PLANS))
    ap.add_argument("--gait")
    ap.add_argument("--timeline", help="timeline json: segments with speed/turn")
    ap.add_argument("--frames", type=int, default=24)
    ap.add_argument("--cycles", type=float, default=1.0)
    ap.add_argument("--out", required=True)
    args = ap.parse_args()
    if args.timeline:
        tl = json.load(open(args.timeline))
        n = args.frames or int(round(tl["segments"][-1]["to"] * tl.get("fps", 24)))
        render_timeline(tl, n, args.out)
        return
    if not args.plan or not args.gait:
        raise SystemExit("need --plan and --gait (or --timeline)")
    outdir = os.path.dirname(args.out) or "."
    os.makedirs(outdir, exist_ok=True)
    for i in range(args.frames):
        p = (i / float(args.frames)) * args.cycles
        txt = build(args.plan, args.gait, p)
        fp = "%s_%04d.forma" % (args.out, i)
        open(fp, "w").write(txt)
        glb = "%s_%04d.glb" % (args.out, i)
        r = subprocess.run([FORM, "eval", "--no-strict", "--out", glb, fp], capture_output=True, text=True)
        if r.returncode != 0:
            print("FAIL", i, (r.stdout or r.stderr)[-300:]); sys.exit(1)
    print("GAIT_OK plan=%s gait=%s frames=%d" % (args.plan, args.gait, args.frames))

if __name__ == "__main__":
    main()

"""Fill the outline from the wrist to the thumb of a built body (body.bin), in place of the hollow
that a realistic hand shows there once the thumb swings out.

Run after build_body.py, with any Python 3 that has numpy (see README.md):
  python fill_thumb.py body.bin figure_standing.rs OUT.bin

A drawing figure's hand widens in a straight, slightly full line from the wrist to the thumb's
second joint. The body's thumb is put out as an open hand holds it (POSE); seen from every side
between the back of the hand and the palm, the outline that falls short of that line is moved out
to it, and the change is carried back through the skinning onto the resting mesh.
Run it once on a fresh body.bin: a second run would fill the bow out a little further.
"""
import re, struct, sys
import numpy as np

POSE = (-31.0, 19.0)   # the thumb's first bone: degrees away from the index, towards the palm
FULL = 0.04            # how far the line bows outwards, as a share of its length
WRIST = -0.5           # where the line starts, along the hand from the wrist (cm)
SIDE = (55.0, 85.0)    # how far round from the thumb's side the change reaches in full / at all

def read(path):
    b = open(path, "rb").read()
    if b[:4] != b"PRBD":
        raise SystemExit("not a Prism body file")
    _, nj, nv, nt = struct.unpack("<4I", b[4:20])
    at, names = 20, []
    for _ in range(nj):
        names.append(b[at + 1:at + 1 + b[at]].decode())
        at += 1 + b[at]
    pos = np.frombuffer(b, "<f4", nv * 3, at).reshape(-1, 3).astype(float)
    inf = np.frombuffer(b, "u1", nv * 8, at + nv * 12).reshape(-1, 4, 2)
    tri = np.frombuffer(b, "<u2", nt * 3, at + nv * 20).reshape(-1, 3).astype(int)
    return b, at, names, pos, inf, tri

def joints(path):
    order, out = [], {}
    for name, parent, off in re.findall(r'\("(\w+)",\s*(\d+),\s*\[([^\]]+)\]\)', open(path, encoding="utf-8").read()):
        base = out[order[int(parent) - 1]] if int(parent) else np.zeros(3)
        out[name] = base + np.array([float(v) for v in off.split(",")])
        order.append(name)
    return out

def unit(v):
    return v / np.linalg.norm(v)

def smoothstep(a, b, x):
    t = np.clip((x - a) / (b - a), 0.0, 1.0)
    return t * t * (3.0 - 2.0 * t)

def outline(p, tri, dirs, at):
    """How far the surface reaches along each of `dirs` (across, out) in each slice of the hand."""
    a, reach = p[:, 0][tri], np.full((len(at), len(dirs)), -99.0)
    q = p[:, 1:] @ dirs.T
    for s, x in enumerate(at):
        for i, j in ((0, 1), (1, 2), (2, 0)):
            hit = (a[:, i] - x) * (a[:, j] - x) < 0
            t = ((x - a[hit, i]) / (a[hit, j] - a[hit, i]))[:, None]
            if hit.any():
                reach[s] = np.maximum(reach[s], (q[tri[hit, i]] * (1 - t) + q[tri[hit, j]] * t).max(0))
    return reach

def fill(pos, inf, tri, names, J, side):
    j = lambda n: J[f"{side}hand{n}_bb_"]
    hand, t1, t2 = j(""), j("thumb1"), j("thumb2")
    u = unit(j("middle1") - hand)
    across = j("pinky1") - j("index1")
    v = unit(across - u * (across @ u))
    n = np.cross(u, v)
    n = n if (t1 - hand) @ n > 0 else -n
    B = np.stack([u, v, n])
    X, base, reach = (pos - hand) @ B.T, B @ (t1 - hand), np.linalg.norm(t2 - t1)
    thumb = [i for i, m in enumerate(names) if m.startswith(f"{side}handthumb")]
    w = np.where(np.isin(inf[:, :, 0], thumb), inf[:, :, 1], 0).sum(1) / inf[:, :, 1].sum(1)
    # The thumb swung out: the turn that takes the hand's direction to the bone's.
    s, c = np.radians(POSE)
    d = np.array([np.cos(c) * np.cos(s), np.cos(c) * np.sin(s), np.sin(c)])
    k = np.array([0.0, -d[2], d[1]])
    K = np.array([[0, -k[2], k[1]], [k[2], 0, -k[0]], [-k[1], k[0], 0]])
    R = np.eye(3) + K + K @ K / (1 + d[0])
    Y = X * (1 - w)[:, None] + ((X - base) @ R.T + base) * w[:, None]
    near = (X[:, 0] > -5) & (X[:, 0] < 13) & (np.abs(X[:, 1]) < 9) & (np.abs(X[:, 2]) < 7)
    tris = tri[near[tri].all(1)]
    knuckle = base + d * reach
    at = np.linspace(WRIST, knuckle[0], 31)
    angles = np.radians(np.arange(-90, 91, 10))
    dirs = np.stack([-np.cos(angles), np.sin(angles)], 1)
    have = outline(Y, tris, dirs, at)
    x = np.linspace(0, 1, len(at))[:, None]
    run = np.sqrt((at[-1] - at[0]) ** 2 + (have[-1] - have[0]) ** 2)
    want = have[0] * (1 - x) + have[-1] * x + FULL * run * 4 * x * (1 - x)
    need = np.maximum(want - have, 0.0)
    for _ in range(3):                                         # no steps along the hand or round it
        need[1:-1] = (need[:-2] + 2 * need[1:-1] + need[2:]) / 4
        need[:, 1:-1] = (need[:, :-2] + 2 * need[:, 1:-1] + need[:, 2:]) / 4
    # The middle of each slice: from the wrist's thumb side to the joint, then along the bone.
    mid = np.stack([np.interp(Y[:, 0], [WRIST, base[0], knuckle[0]], [m0, b, e]) for m0, b, e in zip((-1.0, 0.3), base[1:], knuckle[1:])], 1)
    out = Y[:, 1:] - mid
    turn = np.degrees(np.arctan2(out[:, 1], -out[:, 0]))
    s_, a_ = np.clip((Y[:, 0] - at[0]) / (at[1] - at[0]), 0, len(at) - 1.001), np.clip((turn + 90) / 10, 0, len(dirs) - 1.001)
    i, m, fi, fm = s_.astype(int), a_.astype(int), s_ % 1, a_ % 1
    move = (need[i, m] * (1 - fi) + need[i + 1, m] * fi) * (1 - fm) + (need[i, m + 1] * (1 - fi) + need[i + 1, m + 1] * fi) * fm
    move *= (1 - smoothstep(*SIDE, np.abs(turn))) * near * (Y[:, 0] > at[0]) * (Y[:, 0] < at[-1])
    r = np.radians(turn)
    step = np.stack([np.zeros(len(r)), -np.cos(r) * move, np.sin(r) * move], 1)
    # Back through each vertex's own blend of the two turns.
    M = np.eye(3) * (1 - w)[:, None, None] + R * w[:, None, None]
    print(side, "moved", int((move > 0.01).sum()), "vertices, at most", round(float(move.max()), 2), "cm; short by", round(float(need.max()), 2))
    return pos + np.linalg.solve(M, step[:, :, None])[:, :, 0] @ B

if __name__ == "__main__":
    data, at, names, pos, inf, tri = read(sys.argv[1])
    J = joints(sys.argv[2])
    for side in ("left", "right"):
        pos = fill(pos, inf, tri, names, J, side)
    raw = pos.astype("<f4").tobytes()
    with open(sys.argv[3], "wb") as fh:
        fh.write(data[:at] + raw + data[at + len(raw):])

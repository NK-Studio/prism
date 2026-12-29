"""Build Prism's built-in figure body from Blender Studio's Human Base Meshes (CC0).

Run (see README.md):
  blender -b --disable-autoexec human_base_meshes_bundle.blend --python build_body.py -- OUT_DIR [LEVEL]

The source is a realistic man. Prism's figure is a drawing mannequin, so the script then
simplifies it: no eyeballs, the face and the muscles smoothed, and the proportions set by
`shape.json` (widths and landmark heights as shares of the figure's height; see README.md).
Set SHAPE=none to build without the proportions (to measure the source).

Writes OUT_DIR/body.bin (the mesh, bound to Prism's joints, in the standing rest pose) and
OUT_DIR/standing.rs (the joint table of `prism_doc::figure::standing_figure`).

All maths is in Prism's figure space: centimetres, Y up, facing +Z, the figure's left on +X.
"""
import bpy, sys, math, struct, collections, os, json
from mathutils import Vector, Quaternion, Matrix

argv = sys.argv[sys.argv.index("--") + 1:]
OUT = argv[0]
LEVEL = int(argv[1]) if len(argv) > 1 else 0
BODY = "GEO-body_male_realistic"
_shape = os.environ.get("SHAPE", os.path.join(os.path.dirname(os.path.abspath(__file__)), "shape.json"))
SHAPE = json.load(open(_shape)) if _shape != "none" else None
ARM_OUT = math.radians(13.0)  # how far the resting arms hang away from the body
HEAD_ROUNDS = int(os.environ.get("HEAD_ROUNDS", "6"))   # smoothing passes where the head meets the neck
BODY_ROUNDS = int(os.environ.get("BODY_ROUNDS", "2"))    # and over the muscles
THUMB_TWIST = math.radians(float(os.environ.get("THUMB_TWIST", "0")))
KNUCKLE_BACK = float(os.environ.get("KNUCKLE_BACK", "0.5"))  # how far behind the web a finger's knuckle lies
THUMB_BASE = float(os.environ.get("THUMB_BASE", "0.25"))  # where along its first bone the thumb turns
YAW_AT_HIP = 0.6              # share of the feet's turn-out undone at the hip (the rest at the ankle)

def to_prism(v, cx):
    return Vector(((v.x - cx) * 100.0, v.z * 100.0, -v.y * 100.0))

def to_blender(p):
    return Vector((p.x / 100.0, -p.z / 100.0, p.y / 100.0))

# ---------------------------------------------------------------- source mesh and landmarks
src = bpy.data.objects[BODY]
base = src.data
W = src.matrix_world
xs = [(W @ v.co).x for v in base.vertices]
CX = (min(xs) + max(xs)) / 2
bverts = [to_prism(W @ v.co, CX) for v in base.vertices]
face_set = base.attributes[".sculpt_face_set"].data
vsets = collections.defaultdict(set)
set_verts = collections.defaultdict(set)
for p in base.polygons:
    s = face_set[p.index].value
    for vi in p.vertices:
        vsets[vi].add(s)
        set_verts[s].add(vi)

def centroid(pts):
    c = Vector((0, 0, 0))
    for p in pts:
        c += p
    return c / max(len(pts), 1)

def ring(a, b):
    """Centre of the left-side loop where face sets a and b meet."""
    pts = [bverts[vi] for vi, ss in vsets.items() if a in ss and b in ss and bverts[vi].x > 0.3]
    if not pts:
        raise SystemExit(f"no loop between face sets {a} and {b}")
    return centroid(pts)

def cap(s):
    return centroid([bverts[vi] for vi in set_verts[s]])

# Left-side joints on the mesh as it stands (A pose). Face set ids are those of bundle v1.4.1.
S = {}
S["hips"] = Vector((0, 96.0, 0.5))
S["hips_end"] = Vector((0, 84.0, 0.5))
S["spine"] = Vector((0, 98.0, 0.5))
S["spine1"] = Vector((0, 109.0, 0.0))
S["spine2"] = Vector((0, 120.0, -1.0))
S["neck"] = Vector((0, 138.5, -0.5))
S["head"] = Vector((0, 150.0, 1.5))
S["head_end"] = Vector((0, max(v.y for v in bverts), 1.5))
L = {}
L["shoulder"] = Vector((2.5, 135.5, 0.5))
elbow = ring(12, 21)
arm_ring = ring(1, 21)
L["arm"] = arm_ring + (arm_ring - elbow).normalized() * 2.0   # the joint sits inside the shoulder
L["forearm"] = elbow
L["hand"] = ring(9, 12)
for name, s0 in (("pinky", 64), ("ring", 68), ("middle", 72), ("index", 76)):
    L[f"hand{name}1"] = ring(9, s0)
    L[f"hand{name}2"] = ring(s0, s0 + 1)
    L[f"hand{name}3"] = ring(s0 + 1, s0 + 2)
    L[f"hand{name}4"] = cap(s0 + 3)
    # The loop where a finger leaves the palm is the web between the fingers, half a bone past
    # the knuckle the finger turns about: the joint goes back into the palm by KNUCKLE_BACK of the
    # visible bone. (The palm is then about half the hand, as on CLIP STUDIO's drawing figure, and
    # a fist folds at the knuckles instead of at the webs.)
    _first = L[f"hand{name}2"] - L[f"hand{name}1"]
    L[f"hand{name}1"] = L[f"hand{name}1"] - _first * KNUCKLE_BACK
L["handthumb2"] = ring(80, 81)
# The thumb turns about a point a quarter of the way from its root at the wrist to its first
# knuckle. From the root itself the first bone is half as long again as a drawing figure's
# (CLIP STUDIO's is about a quarter of the hand), and a pose made for one then swings the thumb
# out past the fingers instead of laying it over them.
_thumb_root = L["hand"] + (ring(9, 80) - L["hand"]) * 0.3
L["handthumb1"] = _thumb_root + (L["handthumb2"] - _thumb_root) * THUMB_BASE
L["handthumb3"] = ring(81, 82)
L["handthumb4"] = cap(83)
L["upleg"] = Vector((9.5, 90.0, 0.5))
L["leg"] = ring(15, 24) + Vector((0, 1.0, 0.5))
L["foot"] = ring(14, 15) + Vector((0, 0.8, 0.4))
L["toebase"] = ring(14, 25)
foot_dir = (L["toebase"] - L["foot"]); foot_dir.y = 0; foot_dir.normalize()
L["toebase_end"] = L["toebase"] + foot_dir * 7.5
for k, v in L.items():
    S["left" + k] = v
    S["right" + k] = Vector((-v.x, v.y, v.z))

# The joint tree (Prism / CLIP STUDIO names without the `_bb_` suffix): child -> parent.
PARENT = {"hips": None, "hips_end": "hips", "spine": "hips", "spine1": "spine", "spine2": "spine1", "neck": "spine2", "head": "neck", "head_end": "head"}
for side in ("left", "right"):
    P = lambda n: side + n
    PARENT[P("shoulder")] = "spine2"; PARENT[P("arm")] = P("shoulder"); PARENT[P("forearm")] = P("arm"); PARENT[P("hand")] = P("forearm")
    for d in ("thumb", "index", "middle", "ring", "pinky"):
        PARENT[P(f"hand{d}1")] = P("hand")
        for k in (2, 3, 4):
            PARENT[P(f"hand{d}{k}")] = P(f"hand{d}{k-1}")
    PARENT[P("upleg")] = "hips"; PARENT[P("leg")] = P("upleg"); PARENT[P("foot")] = P("leg"); PARENT[P("toebase")] = P("foot"); PARENT[P("toebase_end")] = P("toebase")
# Bones for weighting: joint -> the point its bone runs to (joints without one carry no skin).
AIM = {"hips": "spine", "spine": "spine1", "spine1": "spine2", "spine2": "neck", "neck": "head", "head": "head_end"}
for side in ("left", "right"):
    P = lambda n: side + n
    AIM.update({P("shoulder"): P("arm"), P("arm"): P("forearm"), P("forearm"): P("hand"), P("hand"): P("handmiddle1"),
                P("upleg"): P("leg"), P("leg"): P("foot"), P("foot"): P("toebase"), P("toebase"): P("toebase_end")})
    for d in ("thumb", "index", "middle", "ring", "pinky"):
        for k in (1, 2, 3):
            AIM[P(f"hand{d}{k}")] = P(f"hand{d}{k+1}")

# ---------------------------------------------------------------- the mesh to bind
if LEVEL > 0:
    for md in src.modifiers:
        if md.type == "MULTIRES":
            md.levels = LEVEL
    ev = src.evaluated_get(bpy.context.evaluated_depsgraph_get())
    me = bpy.data.meshes.new_from_object(ev)
else:
    me = base
verts = [to_prism(W @ v.co, CX) for v in me.vertices]
faces = [tuple(p.vertices) for p in me.polygons]
n_body = len(verts)

work = bpy.data.meshes.new("prism_body")
work.from_pydata([to_blender(p) for p in verts[:n_body]], [], faces[:len(me.polygons)])
work.update()
ob = bpy.data.objects.new("prism_body", work)
scene = bpy.context.scene
scene.collection.objects.link(ob)

arm_data = bpy.data.armatures.new("prism_rig")
rig = bpy.data.objects.new("prism_rig", arm_data)
scene.collection.objects.link(rig)
bpy.context.view_layer.objects.active = rig
bpy.ops.object.mode_set(mode="EDIT")
for j, aim in AIM.items():
    b = arm_data.edit_bones.new(j)
    head = S["hips_end"] if j == "hips" else S[j]   # the pelvis block, not the 2 cm stub
    b.head = to_blender(head)
    b.tail = to_blender(S[aim])
bpy.ops.object.mode_set(mode="OBJECT")
for o in bpy.context.selected_objects:
    o.select_set(False)
ob.select_set(True)
rig.select_set(True)
bpy.context.view_layer.objects.active = rig
bpy.ops.object.parent_set(type="ARMATURE_AUTO")

names = [g.name for g in ob.vertex_groups]
weights = []
for v in work.vertices:
    ws = sorted(((g.weight, names[g.group]) for g in v.groups if g.weight > 1e-4), reverse=True)[:4]
    weights.append(ws)
# Vertices bone heat left out take their nearest weighted neighbour's weights.
missing = [i for i, w in enumerate(weights) if not w]
if missing:
    have = [i for i, w in enumerate(weights) if w]
    for i in missing:
        j = min(have, key=lambda k: (verts[k] - verts[i]).length_squared)
        weights[i] = list(weights[j])
print("PRISM unweighted vertices:", len(missing))

# ---------------------------------------------------------------- the standing rest pose
I = Quaternion()
Y = Vector((0, 1, 0))
def arc(a, b):
    return a.normalized().rotation_difference(b.normalized())

R, T = {}, {}
for j in ("hips", "hips_end", "spine", "spine1", "spine2", "neck", "head", "head_end"):
    R[j], T[j] = I, S[j].copy()
for side, sg in (("left", 1.0), ("right", -1.0)):
    P = lambda n: side + n
    # Legs: straight down, feet forward.
    T[P("upleg")] = S[P("upleg")].copy()
    d1 = S[P("leg")] - S[P("upleg")]
    r0 = arc(d1, -Y)
    f = r0 @ (S[P("toebase")] - S[P("foot")])
    splay = math.atan2(f.x, f.z)
    R[P("upleg")] = Quaternion(Y, -YAW_AT_HIP * splay) @ r0
    T[P("leg")] = T[P("upleg")] - Y * d1.length
    d2 = S[P("foot")] - S[P("leg")]
    R[P("leg")] = arc(R[P("upleg")] @ d2, -Y) @ R[P("upleg")]
    T[P("foot")] = T[P("leg")] - Y * d2.length
    d3 = S[P("toebase")] - S[P("foot")]
    want = Vector((0, d3.y, math.hypot(d3.x, d3.z)))
    R[P("foot")] = arc(R[P("leg")] @ d3, want) @ R[P("leg")]
    T[P("toebase")] = T[P("foot")] + want
    d4 = S[P("toebase_end")] - S[P("toebase")]
    R[P("toebase")] = arc(R[P("foot")] @ d4, Vector((0, 0, 1))) @ R[P("foot")]
    T[P("toebase_end")] = T[P("toebase")] + Vector((0, 0, d4.length))
    # Arms: hanging, a little away from the body; the hand in line, fingers straight in the palm.
    a = Vector((sg * math.sin(ARM_OUT), -math.cos(ARM_OUT), 0))
    R[P("shoulder")], T[P("shoulder")] = I, S[P("shoulder")].copy()
    T[P("arm")] = S[P("arm")].copy()
    d = S[P("forearm")] - S[P("arm")]
    R[P("arm")] = arc(d, a)
    T[P("forearm")] = T[P("arm")] + a * d.length
    d = S[P("hand")] - S[P("forearm")]
    R[P("forearm")] = arc(R[P("arm")] @ d, a) @ R[P("arm")]
    T[P("hand")] = T[P("forearm")] + a * d.length
    u = S[P("handmiddle1")] - S[P("hand")]
    rh = arc(R[P("forearm")] @ u, a) @ R[P("forearm")]
    R[P("hand")] = rh
    # Every digit straight along the hand, the thumb too: the rest shape Prism's hand setup
    # (`figure3d::hand`) bends its shapes from. The knuckles keep their places in the palm.
    for dgt in ("thumb", "index", "middle", "ring", "pinky"):
        j1, j2, j3, j4 = (P(f"hand{dgt}{k}") for k in (1, 2, 3, 4))
        T[j1] = T[P("hand")] + rh @ (S[j1] - S[P("hand")])
        prev = rh
        for ja, jb in ((j1, j2), (j2, j3), (j3, j4)):
            seg = S[jb] - S[ja]
            R[ja] = arc(prev @ seg, a) @ prev
            if dgt == "thumb" and ja == j1:
                # Turn the thumb about itself so it bends the way the fingers do.
                R[ja] = Quaternion(a, sg * THUMB_TWIST) @ R[ja]
            T[jb] = T[ja] + a * seg.length
            prev = R[ja]

# Joint positions rounded to 0.01 cm (the Rust table and the mesh agree exactly), the right side
# the exact mirror of the left.
T = {j: Vector((round(p.x, 2), round(p.y, 2), round(p.z, 2))) for j, p in T.items()}
for j in list(T):
    if j.startswith("right"):
        l = T["left" + j[5:]]
        T[j] = Vector((-l.x, l.y, l.z))

def bake(p, ws):
    """The rest position that skinning carries back onto `p` when the figure takes the mesh's own
    pose: the inverse of the blended joint transforms, not their blend (which would not undo)."""
    A = Matrix(((0, 0, 0), (0, 0, 0), (0, 0, 0)))
    t = Vector((0, 0, 0))
    total = 0.0
    for w, j in ws:
        inv = R[j].inverted().to_matrix()          # rest -> mesh pose: q -> inv (q - T) + S
        A += inv * w
        t += (S[j] - inv @ T[j]) * w
        total += w
    A *= 1.0 / total
    t /= total
    return A.inverted_safe() @ (p - t)

baked = [bake(p, ws) for p, ws in zip(verts, weights)]

# ---------------------------------------------------------------- a mannequin, not a portrait
def weight_of(ws, pred):
    total = sum(w for w, _ in ws)
    return sum(w for w, j in ws if pred(j)) / total

def limb_end(j):
    return "hand" in j or "foot" in j or "toebase" in j

neighbours = [set() for _ in baked]
for f in faces:
    for k in range(len(f)):
        neighbours[f[k]].add(f[k - 1])
        neighbours[f[k - 1]].add(f[k])

def smooth(pts, strength, rounds):
    for _ in range(rounds):
        out = []
        for i, p in enumerate(pts):
            s = strength[i]
            if s <= 0.0 or not neighbours[i]:
                out.append(p)
                continue
            out.append(p.lerp(centroid([pts[n] for n in neighbours[i]]), s))
        pts = out
    return pts

head_w = [weight_of(ws, lambda j: j == "head") for ws in weights]

# The head: a mannequin's, not a portrait. Every head vertex moves out (or in) along its ray from
# the middle of the skull onto a plain shape: an egg for the skull, a narrower one for the jaw, a
# small one for the nose. The ears stay. Eye sockets and the mouth close up, because their
# vertices land on the same surface.
def smoothstep(a, b, x):
    t = min(max((x - a) / (b - a), 0.0), 1.0)
    return t * t * (3.0 - 2.0 * t)

crown = max(p.y for p in baked)
skull = [p for p, w in zip(baked, head_w) if w > 0.9 and p.y > crown - 8.0]
HALF_W = max(abs(p.x) for p in skull)
back, brow = min(p.z for p in skull), max(p.z for p in skull)
HALF_D = (brow - back) / 2.0
HEAD_C = Vector((0.0, crown - 9.5, back + HALF_D))
EGGS = [
    (HEAD_C, Vector((HALF_W, 9.5, HALF_D))),                                             # skull
    (HEAD_C + Vector((0.0, -5.5, HALF_D - 6.0)), Vector((HALF_W * 0.74, 7.6, 6.0))),     # face and jaw
    (HEAD_C + Vector((0.0, -4.6, HALF_D - 0.9)), Vector((1.1, 2.0, 1.7))),               # nose
]
print("PRISM head", round(HALF_W, 2), round(HALF_D, 2), [round(c, 2) for c in HEAD_C])

def egg_radius(d):
    """How far the head reaches from its middle along `d`: the eggs, melted into one shape."""
    total = 0.0
    for c, rad in EGGS:
        o = Vector(((HEAD_C.x - c.x) / rad.x, (HEAD_C.y - c.y) / rad.y, (HEAD_C.z - c.z) / rad.z))
        k = Vector((d.x / rad.x, d.y / rad.y, d.z / rad.z))
        qa, qb, qc = k.dot(k), 2.0 * o.dot(k), o.dot(o) - 1.0
        disc = qb * qb - 4.0 * qa * qc
        if disc >= 0.0:
            total += max((-qb + math.sqrt(disc)) / (2.0 * qa), 0.0) ** MELT
    return total ** (1.0 / MELT)

MELT = 10.0
EAR_X = HALF_W - 0.5
shaped = []
on_head = []
for p, w in zip(baked, head_w):
    d = p - HEAD_C
    f = smoothstep(0.35, 0.85, w)
    if f <= 0.0 or d.length < 1e-6:
        shaped.append(p)
        on_head.append(0.0)
        continue
    d.normalize()
    f *= smoothstep(-0.92, -0.62, d.y)                     # not the throat under the jaw
    if w > 0.15 and d.z > 0.4:
        f = max(f, smoothstep(-0.97, -0.84, d.y))          # the whole face, the mouth's inside too
    ear = smoothstep(EAR_X, EAR_X + 0.9, abs(p.x)) if p.y < HEAD_C.y + 1.5 else 0.0
    f *= 1.0 - ear
    r = egg_radius(d)
    shaped.append(p.lerp(HEAD_C + d * r, f) if r > 0.0 else p)
    on_head.append(f)
baked = shaped
# Faces the move turned inside out (the walls of the mouth and the eye sockets) face out again,
# so every layer of those folds is the same surface.
def facing(f):
    a, b, c = baked[f[0]], baked[f[1]], baked[f[2]]
    return (b - a).cross(c - a).dot(centroid([baked[i] for i in f]) - HEAD_C)
faces = [tuple(reversed(f)) if min(on_head[i] for i in f) > 0.5 and facing(f) < 0.0 else f for f in faces]
edge_use = collections.Counter()
for f in faces:
    for k in range(len(f)):
        edge_use[tuple(sorted((f[k], f[k - 1])))] += 1
open_edges = [e for e, n in edge_use.items() if n == 1]
print("PRISM open edges", len(open_edges), [[round(c, 1) for c in baked[e[0]]] for e in open_edges[:6]])
# Where the head's shape meets the neck (under the jaw, at the nape), ease one into the other.
seam = [0.5 if 0.02 < f < 0.98 else 0.0 for f in on_head]
baked = smooth(baked, seam, HEAD_ROUNDS)
muscles = [0.5 * (1.0 - weight_of(ws, limb_end)) for ws in weights]
baked = smooth(baked, muscles, BODY_ROUNDS)
lift = -min(p.y for p in baked)
baked = [p + Vector((0, lift, 0)) for p in baked]
T = {j: p + Vector((0, lift, 0)) for j, p in T.items()}

print("PRISM crotch", round(min(p.y for p, ws in zip(baked, weights) if abs(p.x) < 0.6 and weight_of(ws, lambda j: j == "hips") > 0.3) / max(p.y for p in baked), 4))

def lut(tab, x):
    x = min(max(x, 0.0), 1.0) * (len(tab) - 1)
    i = int(x)
    k = min(i + 1, len(tab) - 1)
    return tab[i] + (tab[k] - tab[i]) * (x - i)

if SHAPE:
    HH = max(p.y for p in baked)
    T0 = dict(T)
    def ymap(h):
        pts = SHAPE["ymap"]
        for (a0, b0), (a1, b1) in zip(pts, pts[1:]):
            if h <= a1:
                return b0 + (b1 - b0) * (h - a0) / (a1 - a0)
        return h
    def w_torso(p):
        h = p.y / HH
        return Vector((p.x * lut(SHAPE["torso_sx"], h), HH * ymap(h), p.z * lut(SHAPE["torso_sz"], h)))
    def w_leg(p, sg):
        h = p.y / HH
        s = lut(SHAPE["leg_s"], h)
        c0, c1 = sg * HH * lut(SHAPE["leg_c0"], h), sg * HH * lut(SHAPE["leg_c"], h)
        zax = T0["leftupleg"].z
        return Vector((c1 + (p.x - c0) * s, HH * ymap(h), zax + (p.z - zax) * s))
    def w_arm(p, sg):
        side = "left" if sg > 0 else "right"
        B = T0[side + "arm"]
        a = Vector((sg * math.sin(ARM_OUT), -math.cos(ARM_OUT), 0))
        t = (p - B).dot(a)
        r = (p - B) - a * t
        u = (SHAPE["armpit"] - p.y / HH) / (SHAPE["armpit"] - SHAPE["wrist"])
        s = lut(SHAPE["arm_s"], u)
        reach = (T0[side + "hand"] - B).length
        B1 = w_torso(B)
        k = (B1.y - SHAPE["wrist_to"] * HH) / (B.y - T0[side + "hand"].y)
        k = min(max(k, 0.75), 1.2)
        t1 = k * min(t, reach) + lut(SHAPE["arm_s"], 1.0) * max(t - reach, 0.0)
        return B1 + a * t1 + r * s
    def region(j):
        for side, sg in (("left", 1.0), ("right", -1.0)):
            if j.startswith(side):
                rest = j[len(side):]
                if rest in ("upleg", "leg", "foot", "toebase", "toebase_end"):
                    return lambda p: w_leg(p, sg)
                if rest != "shoulder":
                    return lambda p: w_arm(p, sg)
        return w_torso
    REGION = {j: region(j) for j in T}
    print("PRISM arm", round(T0["leftarm"].y / HH, 4), round(T0["lefthand"].y / HH, 4), "->", round(w_arm(T0["leftarm"], 1.0).y / HH, 4), round(w_arm(T0["lefthand"], 1.0).y / HH, 4))
    def warp(p, ws):
        out = Vector((0, 0, 0))
        total = 0.0
        for w, j in ws:
            out += REGION[j](p) * w
            total += w
        return out / total
    baked = [warp(p, ws) for p, ws in zip(baked, weights)]
    T = {j: REGION[j](p) for j, p in T.items()}
    lift = -min(p.y for p in baked)
    baked = [p + Vector((0, lift, 0)) for p in baked]
    T = {j: p + Vector((0, lift, 0)) for j, p in T.items()}

T = {j: Vector((round(p.x, 2), round(p.y, 2), round(p.z, 2))) for j, p in T.items()}
for j in list(T):
    if j.startswith("right"):
        l = T["left" + j[5:]]
        T[j] = Vector((-l.x, l.y, l.z))

# ---------------------------------------------------------------- write
joint_names = sorted(AIM)  # joints that carry skin
index = {j: i for i, j in enumerate(joint_names)}
tris = []
for f in faces:
    for k in range(1, len(f) - 1):
        tris.append((f[0], f[k], f[k + 1]))
if len(baked) > 65535:
    raise SystemExit("too many vertices for 16-bit indices")
os.makedirs(OUT, exist_ok=True)
with open(os.path.join(OUT, "body.bin"), "wb") as fh:
    fh.write(b"PRBD")
    fh.write(struct.pack("<4I", 1, len(joint_names), len(baked), len(tris)))
    for j in joint_names:
        n = (j + "_bb_").encode()
        fh.write(struct.pack("<B", len(n)) + n)
    for p in baked:
        fh.write(struct.pack("<3f", p.x, p.y, p.z))
    for ws in weights:
        total = sum(w for w, _ in ws)
        q = [int(round(w / total * 255)) for w, _ in ws]
        q[0] += 255 - sum(q)
        row = [(index[j], w) for (_, j), w in zip(ws, q)] + [(0, 0)] * (4 - len(ws))
        for j, w in row:
            fh.write(struct.pack("<2B", j, w))
    for t in tris:
        fh.write(struct.pack("<3H", *t))

children = collections.defaultdict(list)
for c, p in PARENT.items():
    children[p].append(c)
order = []
def walk(j):
    order.append(j)
    for c in children[j]:
        walk(c)
walk("hips")
with open(os.path.join(OUT, "standing.rs"), "w", newline="\n") as fh:
    for j in order:
        p = PARENT[j]
        o = T[j] - (T[p] if p else Vector((0, 0, 0)))
        pi = order.index(p) + 1 if p else 0
        fh.write(f'    ("{j}_bb_", {pi}, [{o.x:.2f}, {o.y:.2f}, {o.z:.2f}]),\n')
print("PRISM wrote", len(baked), "vertices", len(tris), "triangles", "height", round(max(p.y for p in baked), 2))

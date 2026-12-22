"""Hideout'un ortak parçaları: malzemeler ve temel biçimler. Blender içinde çalışır."""
import bpy, bmesh, math, random
from math import sin, cos, pi, tau
from mathutils import Vector as V, Matrix, Euler, noise

# ---------------------------------------------------------------- malzemeler

class Nodes:
    def __init__(self, name):
        self.m = bpy.data.materials.new(name)
        self.m.use_nodes = True
        self.t = self.m.node_tree
        self.t.nodes.clear()

    def n(self, kind, _out=0, **ins):
        node = self.t.nodes.new(kind)
        for k, v in ins.items():
            if k.startswith('p_'):
                setattr(node, k[2:], v)
        for k, v in ins.items():
            if k.startswith('p_'):
                continue
            k = int(k[1:]) if k[0] == 'i' and k[1:].isdigit() else k.replace('_', ' ')
            self.put(node.inputs[k], v)
        return node

    def put(self, sock, v):
        if hasattr(v, 'outputs'):
            v = v.outputs[0]
        if isinstance(v, bpy.types.NodeSocket):
            self.t.links.new(v, sock)
        elif isinstance(v, (tuple, list)) and len(v) == 3 and sock.type == 'RGBA':
            sock.default_value = (*v, 1)
        else:
            sock.default_value = v

    def math(self, op, a, b=0.0, clamp=False):
        return self.n('ShaderNodeMath', p_operation=op, p_use_clamp=clamp, i0=a, i1=b)

    def mix(self, f, a, b, kind='MIX'):
        n = self.t.nodes.new('ShaderNodeMix')
        n.data_type, n.blend_type = 'RGBA', kind
        self.put(n.inputs[0], f); self.put(n.inputs[6], a); self.put(n.inputs[7], b)
        return n.outputs[2]

    def ramp(self, f, a, b):
        """0 below a, 1 above b."""
        n = self.n('ShaderNodeMapRange', p_interpolation_type='SMOOTHSTEP', Value=f, From_Min=a, From_Max=b)
        return n.outputs[0]

    def coords(self):
        """Every part gets its own piece of the pattern."""
        c = self.n('ShaderNodeTexCoord').outputs['Object']
        r = self.n('ShaderNodeObjectInfo').outputs['Random']
        k = self.n('ShaderNodeCombineXYZ', i0=self.math('MULTIPLY', r, 37.0), i1=self.math('MULTIPLY', r, 91.0), i2=self.math('MULTIPLY', r, 53.0))
        return self.n('ShaderNodeVectorMath', p_operation='ADD', i0=c, i1=k).outputs[0]

    def noise(self, at, scale, detail=6.0, rough=0.6, warp=0.0):
        return self.n('ShaderNodeTexNoise', Vector=at, Scale=scale, Detail=detail, Roughness=rough, Distortion=warp).outputs[0]

    def edges(self, r):
        """1 on worn outer edges."""
        b = self.n('ShaderNodeBevel', p_samples=4, Radius=r)
        g = self.n('ShaderNodeNewGeometry').outputs['Normal']
        d = self.n('ShaderNodeVectorMath', p_operation='DOT_PRODUCT', i0=b, i1=g).outputs['Value']
        return self.math('SUBTRACT', 1.0, d)

    def cavity(self, dist):
        """1 in the open, 0 in corners."""
        return self.n('ShaderNodeAmbientOcclusion', p_samples=6, Distance=dist).outputs['AO']

    def done(self, **k):
        s = self.n('ShaderNodeBsdfPrincipled', **k)
        self.n('ShaderNodeOutputMaterial', Surface=s)
        return self.m


def bumped(q, fine, strength, dist=0.02):
    return q.n('ShaderNodeBump', Strength=strength, Distance=dist, Height=fine).outputs[0]


def stone(name, dark, light, moss=0.0, wet=0.0, blood=0.0):
    q = Nodes(name); at = q.coords()
    big, fine = q.noise(at, 1.6), q.noise(at, 14, 8, 0.7)
    cells = q.n('ShaderNodeTexVoronoi', p_feature='DISTANCE_TO_EDGE', Vector=q.mix(0.12, at, q.n('ShaderNodeTexNoise', Vector=at, Scale=3.0).outputs[1]), Scale=1.5).outputs[0]
    crack = q.math('MULTIPLY', q.math('SUBTRACT', 1.0, q.ramp(cells, 0.0, 0.028)), q.ramp(q.noise(at, 0.9, 2), 0.5, 0.62))
    c = q.mix(q.ramp(big, 0.32, 0.7), dark, light)
    c = q.mix(0.7, c, q.mix(q.ramp(fine, 0.3, 0.75), (0.12, 0.12, 0.12), (1.6, 1.55, 1.45)), 'MULTIPLY')
    open_ = q.ramp(q.cavity(0.18), 0.25, 0.95)
    c = q.mix(open_, q.mix(1.0, c, (0.22, 0.19, 0.16), 'MULTIPLY'), c)
    worn = q.math('MULTIPLY', q.ramp(q.edges(0.035), 0.015, 0.14), q.ramp(fine, 0.35, 0.6))
    c = q.mix(q.math('MULTIPLY', worn, 0.6), c, tuple(min(1, x * 2.1) for x in light))
    if moss:
        up = q.n('ShaderNodeSeparateXYZ', i0=q.n('ShaderNodeNewGeometry').outputs['Normal']).outputs[2]
        m = q.math('MULTIPLY', q.ramp(q.noise(at, 2.2, 8, 0.75), 0.53, 0.66), q.ramp(up, 0.2, 0.8))
        c = q.mix(q.math('MULTIPLY', m, moss), c, (0.035, 0.048, 0.018))
    if blood:
        b = q.math('MULTIPLY', q.ramp(q.noise(at, 1.3, 9, 0.7, 0.8), 0.6, 0.7), blood)
        c = q.mix(b, c, (0.03, 0.002, 0.002))
    c = q.mix(crack, c, (0.006, 0.005, 0.005))
    h = q.math('SUBTRACT', q.math('ADD', q.math('MULTIPLY', fine, 0.8), big), q.math('MULTIPLY', crack, 1.6))
    rough = q.n('ShaderNodeMapRange', Value=fine, i3=0.92 - wet, i4=0.6 - wet).outputs[0]
    return q.done(Base_Color=c, Roughness=rough, Normal=bumped(q, h, 1.0, 0.045))


def metal(name, base, bright, dirt, rough=0.36, stain=0.5, wear=0.05):
    """Bright where it is touched, dark and dull where nobody cleans."""
    q = Nodes(name); at = q.coords()
    fine, big = q.noise(at, 26, 6, 0.7), q.noise(at, 5, 7, 0.68)
    c = q.mix(q.ramp(big, 0.3, 0.7), base, tuple(x * 0.6 for x in base))
    open_ = q.ramp(q.cavity(0.07), 0.35, 0.95)
    dull = q.math('MULTIPLY', q.ramp(big, 0.44, 0.62), stain)
    dull = q.math('MAXIMUM', dull, q.math('MULTIPLY', q.math('SUBTRACT', 1.0, open_), 0.92))
    e = q.math('MULTIPLY', q.ramp(q.edges(0.018), 0.01, wear * 2.4), q.ramp(fine, 0.3, 0.6))
    c = q.mix(e, c, bright)
    dull = q.math('MULTIPLY', dull, q.math('SUBTRACT', 1.0, e))
    c = q.mix(dull, c, dirt)
    r = q.math('ADD', q.math('MULTIPLY', dull, 0.42), q.n('ShaderNodeMapRange', Value=fine, i3=rough - 0.1, i4=rough + 0.16).outputs[0])
    return q.done(Base_Color=c, Metallic=q.math('SUBTRACT', 1.0, q.math('MULTIPLY', dull, 0.75)), Roughness=r, Normal=bumped(q, q.math('ADD', fine, big), 0.4, 0.008))


def wood(name, dark, light):
    """The grain runs along the longest side of a part, which is its x."""
    q = Nodes(name); at = q.coords()
    long_ = q.n('ShaderNodeMapping', Vector=at, Scale=(1.1, 13, 13)).outputs[0]
    grain, big = q.noise(long_, 2.2, 9, 0.72, 0.6), q.noise(at, 2.4)
    c = q.mix(q.ramp(grain, 0.3, 0.72), dark, light)
    c = q.mix(q.math('MULTIPLY', q.ramp(big, 0.45, 0.7), 0.6), c, tuple(x * 0.45 for x in dark))
    open_ = q.ramp(q.cavity(0.12), 0.3, 0.95)
    c = q.mix(open_, tuple(x * 0.2 for x in dark), c)
    e = q.math('MULTIPLY', q.ramp(q.edges(0.02), 0.02, 0.15), q.ramp(grain, 0.35, 0.6))
    c = q.mix(q.math('MULTIPLY', e, 0.55), c, tuple(min(1, x * 2.4) for x in light))
    return q.done(Base_Color=c, Roughness=q.n('ShaderNodeMapRange', Value=grain, i3=0.85, i4=0.5).outputs[0], Normal=bumped(q, grain, 1.0, 0.035))


def plain(name, dark, light, rough, scale=6.0, bump=0.4, soft=0.0, edge=None):
    """Bone, wax, parchment, cloth, leather."""
    q = Nodes(name); at = q.coords()
    big, fine = q.noise(at, scale, 8, 0.7), q.noise(at, scale * 6, 5)
    c = q.mix(q.ramp(big, 0.3, 0.7), dark, light)
    open_ = q.ramp(q.cavity(0.08), 0.2, 0.95)
    c = q.mix(open_, tuple(x * 0.3 for x in dark), c)
    if edge:
        c = q.mix(q.ramp(q.edges(0.02), 0.02, 0.2), c, edge)
    return q.done(Base_Color=c, Roughness=rough, Subsurface_Weight=soft, Subsurface_Scale=0.03, Normal=bumped(q, q.math('ADD', big, fine), bump, 0.01))


GLOWS = {}

def glow(thing, colour, power, name='', kind='plain'):
    """Shines only while its thing's lamp is lit; `power` is noted for that."""
    key = f'isik {thing} {name}'
    if key in bpy.data.materials:
        return bpy.data.materials[key]
    q = Nodes(key); at = q.n('ShaderNodeTexCoord').outputs['Object']
    c, k = colour, 1.0
    if kind == 'smoke':
        a = q.noise(at, 2.6, 8, 0.65, 1.8)
        face = q.math('SUBTRACT', 1.0, q.n('ShaderNodeLayerWeight', Blend=0.35).outputs[1])
        k = q.math('MULTIPLY', q.math('POWER', q.ramp(a, 0.34, 0.78), 1.7), q.math('ADD', 0.25, face))
        c = q.mix(q.ramp(a, 0.5, 0.85), colour, (1, 1, 1))
    elif kind == 'swirl':
        s = q.n('ShaderNodeSeparateXYZ', i0=at)
        x, z = s.outputs[0], q.math('MULTIPLY', s.outputs[2], 0.62)
        r = q.math('SQRT', q.math('ADD', q.math('MULTIPLY', x, x), q.math('MULTIPLY', z, z)))
        ang = q.math('ADD', q.math('ARCTAN2', z, x), q.math('DIVIDE', 0.75, q.math('ADD', r, 0.16)))
        w = q.n('ShaderNodeCombineXYZ', i0=q.math('COSINE', ang), i1=q.math('SINE', ang), i2=q.math('MULTIPLY', r, 2.6))
        a = q.noise(w, 2.3, 9, 0.66, 0.5)
        arms = q.math('POWER', q.ramp(a, 0.36, 0.72), 2.0)
        heart = q.math('SUBTRACT', 1.0, q.ramp(r, 0.0, 0.34))
        k = q.math('ADD', q.math('ADD', q.math('MULTIPLY', arms, 1.25), 0.07), q.math('MULTIPLY', heart, 0.9))
        c = q.mix(q.math('MULTIPLY', q.math('ADD', q.math('MULTIPLY', arms, 0.35), heart), 0.75, True), colour, (0.85, 0.98, 1))
    elif kind == 'flame':
        g = q.n('ShaderNodeSeparateXYZ', i0=q.n('ShaderNodeTexCoord').outputs['Generated']).outputs[2]
        c = q.mix(q.ramp(g, 0.1, 0.95), tuple(min(1, x * 0.6 + 0.5) for x in colour), colour)
    elif kind == 'gem':
        # Every face a different depth.
        g = q.n('ShaderNodeNewGeometry').outputs['Normal']
        d = q.n('ShaderNodeVectorMath', p_operation='DOT_PRODUCT', i0=g, i1=(0.45, -0.5, 0.74)).outputs['Value']
        k = q.math('ADD', 0.22, q.math('POWER', q.ramp(d, -0.3, 1.0), 2.2))
        c = q.mix(q.ramp(d, 0.75, 1.0), colour, tuple(min(1, x * 0.6 + 0.4) for x in colour))
    elif kind == 'ember':
        a = q.noise(at, 9, 7, 0.7)
        k = q.math('POWER', q.ramp(a, 0.38, 0.68), 1.6)
        c = q.mix(q.ramp(a, 0.55, 0.75), colour, (1, 0.75, 0.35))
    amount = q.n('ShaderNodeValue'); amount.name = 'guc'; amount.outputs[0].default_value = power
    e = q.n('ShaderNodeEmission', Color=c, Strength=q.math('MULTIPLY', amount, k))
    if kind == 'beam':
        # Thick in the middle, gone at the rim and towards the top.
        face = q.math('SUBTRACT', 1.0, q.n('ShaderNodeLayerWeight', Blend=0.5).outputs[1])
        g = q.n('ShaderNodeSeparateXYZ', i0=q.n('ShaderNodeTexCoord').outputs['Generated']).outputs[2]
        a = q.math('MULTIPLY', q.math('POWER', face, 3.0), q.math('SUBTRACT', 1.0, q.ramp(g, 0.35, 1.0)))
        e = q.n('ShaderNodeMixShader', i0=a, i1=q.n('ShaderNodeBsdfTransparent'), i2=e)
    elif kind == 'gem':
        # Lit from within, cut faces still catch the light.
        e = q.n('ShaderNodeAddShader', i0=e, i1=q.n('ShaderNodeBsdfPrincipled', Base_Color=tuple(x * 0.5 for x in colour), Roughness=0.12))
    elif kind in ('smoke', 'ember'):
        e = q.n('ShaderNodeAddShader', i0=e, i1=q.n('ShaderNodeBsdfPrincipled', Base_Color=tuple(x * 0.06 for x in colour), Roughness=0.35 if kind != 'ember' else 0.9))
    q.n('ShaderNodeOutputMaterial', Surface=e)
    GLOWS.setdefault(thing, []).append((amount, power))
    return q.m


MATS = {}

def materials():
    MATS.update(
        kaldirim=stone('kaldirim', (0.045, 0.042, 0.042), (0.15, 0.138, 0.128), 0.5, 0.2, 0.75),
        tas=stone('tas', (0.07, 0.064, 0.06), (0.23, 0.21, 0.185), 0.35),
        kara=stone('kara', (0.022, 0.023, 0.027), (0.085, 0.085, 0.092), 0.0, 0.25),
        toprak=stone('toprak', (0.018, 0.015, 0.013), (0.06, 0.05, 0.042)),
        demir=metal('demir', (0.085, 0.083, 0.085), (0.5, 0.49, 0.47), (0.05, 0.022, 0.011), 0.42, 0.6),
        celik=metal('celik', (0.3, 0.3, 0.31), (0.75, 0.74, 0.72), (0.05, 0.035, 0.028), 0.27, 0.35),
        altin=metal('altin', (0.72, 0.42, 0.13), (1.0, 0.74, 0.34), (0.055, 0.03, 0.012), 0.3, 0.35),
        tunc=metal('tunc', (0.3, 0.16, 0.065), (0.85, 0.54, 0.24), (0.028, 0.026, 0.018), 0.36, 0.6),
        gumus=metal('gumus', (0.4, 0.4, 0.42), (0.85, 0.85, 0.86), (0.03, 0.03, 0.035), 0.28, 0.55),
        ahsap=wood('ahsap', (0.014, 0.009, 0.007), (0.068, 0.041, 0.026)),
        eski=wood('eski', (0.02, 0.016, 0.013), (0.105, 0.081, 0.062)),
        kemik=plain('kemik', (0.11, 0.075, 0.042), (0.42, 0.34, 0.23), 0.6, 7, 0.35, 0.1),
        mum=plain('mum', (0.3, 0.22, 0.13), (0.52, 0.42, 0.28), 0.42, 5, 0.15, 0.5),
        kagit=plain('kagit', (0.25, 0.165, 0.085), (0.56, 0.43, 0.26), 0.9, 4, 0.35),
        muhur=plain('muhur', (0.16, 0.008, 0.008), (0.32, 0.02, 0.016), 0.35, 9, 0.2),
        kumas=plain('kumas', (0.028, 0.004, 0.005), (0.1, 0.013, 0.012), 0.95, 5, 0.6, 0.0, (0.21, 0.05, 0.035)),
        deri=plain('deri', (0.03, 0.017, 0.012), (0.1, 0.052, 0.032), 0.55, 9, 0.6, 0.0, (0.24, 0.14, 0.08)),
        murekkep=plain('murekkep', (0.02, 0.012, 0.008), (0.035, 0.02, 0.012), 0.9),
    )

# ---------------------------------------------------------------- biçimler

class Kit:
    """Puts parts into one thing; everything is given in the thing's own space (-y looks at you)."""

    def __init__(self, name, at=(0, 0, 0), turn=0.0, seed=1):
        self.name = name
        self.c = bpy.data.collections.new(name)
        bpy.context.scene.collection.children.link(self.c)
        self.w = Matrix.Translation(V(at)) @ Matrix.Rotation(-turn, 4, 'Z')
        self.r = random.Random(seed)

    def put(self, me, mat, at=(0, 0, 0), rot=(0, 0, 0), size=1.0, bevel=0.0, smooth=True):
        """`mat` is a name of MATS or a material."""
        o = bpy.data.objects.new(self.name, me)
        m = MATS[mat] if isinstance(mat, str) else mat
        if not me.materials:
            me.materials.append(m)
        o.matrix_world = self.w @ Matrix.Translation(V(at)) @ Euler(rot).to_matrix().to_4x4() @ Matrix.Scale(size, 4)
        self.c.objects.link(o)
        if smooth and len(me.polygons):
            me.polygons.foreach_set('use_smooth', [True] * len(me.polygons))
        if bevel:
            b = o.modifiers.new('b', 'BEVEL')
            b.width, b.segments, b.limit_method, b.angle_limit, b.harden_normals = bevel, 2, 'ANGLE', 0.6, True
        if me.get('duz'):
            # Big faces stay flat; only the worn edges are round.
            o.modifiers.new('n', 'WEIGHTED_NORMAL').weight = 90
        return o

    def j(self, k):
        return self.r.uniform(-k, k)


def mesh(bm, name='p'):
    me = bpy.data.meshes.new(name)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.to_mesh(me); bm.free()
    return me


def ruffle(bm, amount, scale, seed, fine=0.35):
    """Weathers a dense mesh."""
    bm.normal_update()
    off = V((seed * 7.13 % 91, seed * 3.7 % 53, seed * 11.9 % 71))
    for v in bm.verts:
        p = v.co * scale + off
        k = noise.fractal(p, 1.0, 2.0, 3) + fine * noise.noise(p * 5.0)
        v.co += v.normal * (k * amount)


def cube(x, y, z):
    """Full sizes."""
    bm = bmesh.new()
    bmesh.ops.create_cube(bm, size=1.0)
    for v in bm.verts:
        v.co = V((v.co.x * x, v.co.y * y, v.co.z * z))
    return bm


def refine(bm, step):
    """Cuts long edges until the mesh can be bent."""
    for _ in range(7):
        long_ = [e for e in bm.edges if e.calc_length() > step]
        if not long_:
            break
        bmesh.ops.subdivide_edges(bm, edges=long_, cuts=1, use_grid_fill=True)
    return bm


def block(x, y, z, rough=0.02, seed=1, step=0.09, edge=0.03, scale=3.0):
    """A hewn stone."""
    bm = cube(x, y, z)
    bmesh.ops.bevel(bm, geom=bm.edges[:], offset=min(edge, x / 3, y / 3, z / 3), segments=2, affect='EDGES')
    refine(bm, step)
    ruffle(bm, rough, scale, seed)
    me = mesh(bm)
    me['duz'] = 1
    return me


def prism(pts, depth):
    """A flat outline in x and z, `depth` thick in y."""
    bm = bmesh.new()
    a = [bm.verts.new((x, -depth / 2, z)) for x, z in pts]
    b = [bm.verts.new((x, depth / 2, z)) for x, z in pts]
    bm.faces.new(a); bm.faces.new(b[::-1])
    for i in range(len(pts)):
        k = (i + 1) % len(pts)
        bm.faces.new((a[i], b[i], b[k], a[k]))
    return bm


def turned(profile, n=32, wave=None):
    """Turned on a lathe: (radius, height) from the bottom up. `wave(a, i)` scales the radius."""
    bm = bmesh.new()
    rings = []
    for i, (r, z) in enumerate(profile):
        if r < 1e-5:
            rings.append([bm.verts.new((0, 0, z))] * n)
        else:
            rings.append([bm.verts.new((r * (wave(tau * k / n, i) if wave else 1) * cos(tau * k / n), r * (wave(tau * k / n, i) if wave else 1) * sin(tau * k / n), z)) for k in range(n)])
    for a, b in zip(rings, rings[1:]):
        for k in range(n):
            f = [a[k], a[(k + 1) % n], b[(k + 1) % n], b[k]]
            f = list(dict.fromkeys(f))
            if len(f) > 2:
                bm.faces.new(f)
    for ring in (rings[0], rings[-1]):
        if len(set(ring)) > 2:
            bm.faces.new(ring)
    return mesh(bm)


def tube(pts, r, n=8, taper=None, flat=1.0):
    """A bent rod through the points."""
    pts = [V(p) for p in pts]
    bm = bmesh.new()
    rings, side = [], None
    for i, p in enumerate(pts):
        d = (pts[min(i + 1, len(pts) - 1)] - pts[max(i - 1, 0)]).normalized()
        if side is None:
            side = d.orthogonal().normalized()
        side = (side - d * side.dot(d)).normalized()
        up = d.cross(side)
        q = r * (taper(i / (len(pts) - 1)) if taper else 1)
        rings.append([bm.verts.new(p + side * (cos(tau * k / n) * q) + up * (sin(tau * k / n) * q * flat)) for k in range(n)])
    for a, b in zip(rings, rings[1:]):
        for k in range(n):
            bm.faces.new((a[k], a[(k + 1) % n], b[(k + 1) % n], b[k]))
    bm.faces.new(rings[0]); bm.faces.new(rings[-1])
    return mesh(bm)


def bend(points, n=10):
    """A smooth line through a few points."""
    p = [V(x) for x in points]
    p = [p[0] * 2 - p[1]] + p + [p[-1] * 2 - p[-2]]
    out = []
    for i in range(1, len(p) - 2):
        for k in range(n):
            t = k / n
            a, b, c, d = p[i - 1:i + 3]
            out.append(0.5 * ((2 * b) + (c - a) * t + (2 * a - 5 * b + 4 * c - d) * t * t + (3 * b - a - 3 * c + d) * t ** 3))
    return out + [p[-2]]


def swept(path, section, closed=False):
    """Pulls an outline (across, y) along a line in the x z plane."""
    bm = bmesh.new()
    n, rings = len(path), []
    for i, (x, z) in enumerate(path):
        a, b = path[(i - 1) % n if closed else max(i - 1, 0)], path[(i + 1) % n if closed else min(i + 1, n - 1)]
        dx, dz = b[0] - a[0], b[1] - a[1]
        l = math.hypot(dx, dz) or 1
        nx, nz = -dz / l, dx / l
        rings.append([bm.verts.new((x + nx * s, y, z + nz * s)) for s, y in section])
    m = len(section)
    for i in range(n if closed else n - 1):
        a, b = rings[i], rings[(i + 1) % n]
        for k in range(m):
            bm.faces.new((a[k], a[(k + 1) % m], b[(k + 1) % m], b[k]))
    if not closed:
        bm.faces.new(rings[0]); bm.faces.new(rings[-1])
    return bm


def ogive(w, spring, foot=0.0, n=14, sharp=1.35):
    """A pointed arch: half width, height where it starts to bend, foot. Left to right."""
    R = w * 2 * sharp / 1.35
    cx = R - w
    top = math.acos(cx / R)
    right = [(-cx + R * cos(top * k / n), spring + R * sin(top * k / n)) for k in range(n + 1)]
    left = [(-x, z) for x, z in right]
    return [(-w, foot)] + left[:-1] + right[::-1] + [(w, foot)], spring + R * sin(top)


def ball(r, n=3):
    bm = bmesh.new()
    bmesh.ops.create_icosphere(bm, subdivisions=n, radius=r)
    return mesh(bm)


def ring(R, r, n=40, m=8):
    bm = bmesh.new()
    rs = [[bm.verts.new(((R + r * cos(tau * k / m)) * cos(tau * i / n), (R + r * cos(tau * k / m)) * sin(tau * i / n), r * sin(tau * k / m))) for k in range(m)] for i in range(n)]
    for i in range(n):
        a, b = rs[i], rs[(i + 1) % n]
        for k in range(m):
            bm.faces.new((a[k], b[k], b[(k + 1) % m], a[(k + 1) % m]))
    return mesh(bm)


def rock(r, seed, squash=0.7, n=3):
    bm = bmesh.new()
    bmesh.ops.create_icosphere(bm, subdivisions=n, radius=r)
    q = random.Random(seed)
    # Broken faces: cut the ball with a few planes.
    for _ in range(9):
        d = V((q.gauss(0, 1), q.gauss(0, 1), q.gauss(0, 1))).normalized()
        k = r * q.uniform(0.62, 0.9)
        for v in bm.verts:
            over = v.co.dot(d) - k
            if over > 0:
                v.co -= d * over
    for v in bm.verts:
        v.co.z *= squash
    ruffle(bm, r * 0.05, 2.5 / r, seed)
    return mesh(bm)


_KEPT = {}

def kept(key, make):
    if key not in _KEPT:
        _KEPT[key] = make()
    return _KEPT[key]


def _skull():
    bm = bmesh.new()
    bmesh.ops.create_icosphere(bm, subdivisions=6, radius=1.0)
    dent = lambda p, c, r: math.exp(-((p - V(c)).length / r) ** 4)
    for v in bm.verts:
        d = v.co.normalized()
        p = V((d.x * 0.66, d.y * 0.80, d.z * 0.66))
        # The face hangs below the front.
        front = max(0.0, -d.y)
        low = max(0.0, -d.z)
        p.z -= 0.62 * low * front ** 0.5
        p.x *= 1 - 0.34 * low ** 1.6 - 0.10 * front * max(0, 1 - abs(d.z) * 3)
        if d.y > 0:
            p.z += 0.28 * low * d.y
        p.y += 0.10 * low * front
        # Brow and cheek bones.
        for s in (-1, 1):
            p += V((s * 0.04, -0.10, 0.02)) * math.exp(-((d - V((s * 0.34, -0.86, 0.22)).normalized()).length / 0.22) ** 2)
            p += V((s * 0.10, -0.07, 0.0)) * math.exp(-((d - V((s * 0.56, -0.74, -0.32)).normalized()).length / 0.2) ** 2)
        k = max(dent(d, V((s * 0.36, -0.90, -0.06)).normalized(), 0.31) for s in (-1, 1))
        p.y += 0.42 * k
        p.y += 0.3 * dent(d, V((0, -0.88, -0.46)).normalized(), 0.15)
        for s in (-1, 1):
            p.x -= s * 0.09 * dent(d, V((s * 0.88, -0.36, -0.12)).normalized(), 0.3)
        v.co = p
    bm.verts.ensure_lookup_table()
    ruffle(bm, 0.012, 3.0, 5)
    # Teeth.
    for i in range(9):
        a = (i - 4) * 0.155
        t = bmesh.ops.create_cube(bm, size=1.0)['verts']
        m = Matrix.Translation(V((sin(a) * 0.38, -0.08 - cos(a) * 0.52, -0.98))) @ Matrix.Rotation(-a, 4, 'Z') @ Matrix.Diagonal((0.052, 0.05, 0.17 - 0.05 * (i % 3 == 1), 1))
        for v in t:
            v.co = m @ v.co
    me = bpy.data.meshes.new('kafatasi'); bm.to_mesh(me); bm.free()
    return me


def skull(k, at, size, rot=(0, 0, 0), mat='kemik'):
    """`size` is about half its height; it looks at you."""
    me = kept(('kafa', str(mat)), _skull)
    # It looks up a little, towards whoever stands above.
    return k.put(me, mat, at, (rot[0] - 0.42, rot[1], rot[2]), size)


def bone(k, a, b, r):
    a, b = V(a), V(b)
    pts = [a.lerp(b, t / 12) for t in range(13)]
    k.put(tube(pts, r, 8, lambda t: 0.75 + 0.9 * abs(t * 2 - 1) ** 6), 'kemik')
    for e in (a, b):
        for s in (-1, 1):
            side = (b - a).orthogonal().normalized() * (r * 0.8 * s)
            k.put(kept('kemik ucu', lambda: ball(1, 2)), 'kemik', e + side, size=r * 1.25)


def flame(k, at, size, colour, power=6.0):
    me = kept('alev', lambda: turned([(0, 0), (0.32, 0.12), (0.46, 0.34), (0.42, 0.62), (0.27, 1.0), (0.11, 1.45), (0, 1.85)], 12))
    me = kept(('alev', k.name), me.copy)
    k.put(me, glow(k.name, colour, power, 'alev', 'flame'), at, (k.j(0.1), k.j(0.1), 0), size)


def candle(k, at, r=0.045, h=0.2, colour=None, lit=True):
    """With wax running down and a foot of old wax."""
    x, y, z = at
    s = k.r.randrange(1000)
    prof = [(r * 1.9, 0), (r * 1.6, r * 0.3), (r * 1.08, r * 0.9), (r, h * 0.5), (r * 0.98, h * 0.93), (r * 0.8, h), (r * 0.5, h - r * 0.35), (0, h - r * 0.4)]
    k.put(turned(prof, 20, lambda a, i: 1 + (0.13 if i < 6 else 0.02) * noise.noise(V((cos(a) * 2, sin(a) * 2, i * 0.35 + s)))), 'mum', at, (k.j(0.05), k.j(0.05), 0))
    if lit:
        flame(k, (x, y, z + h - r * 0.3), r * 0.95, colour or (1.0, 0.45, 0.12))


def chain(k, pts, size=0.05, mat='demir'):
    """Links along a hanging line."""
    p = bend(pts, 24)
    link = kept(('halka', mat), lambda: _link())
    gone, i, turn = 0.0, 0, 0
    step = size * 1.5
    for a, b in zip(p, p[1:]):
        gone += (b - a).length
        if gone >= step:
            gone -= step
            d = (b - a).normalized()
            m = d.to_track_quat('X', 'Z').to_matrix().to_4x4() @ Matrix.Rotation(pi / 2 * (turn % 2) + 0.3, 4, 'X')
            k.put(link, mat, b, m.to_euler(), size)
            turn += 1


def _link():
    n, m = 20, 6
    path = []
    for i in range(n):
        a = tau * i / n
        path.append(V((cos(a) * 0.55 + (0.42 if cos(a) > 0 else -0.42), sin(a) * 0.52, 0)))
    path = path + [path[0], path[1]]
    return tube(path, 0.17, m)


def coin():
    prof = [(0, -0.09), (0.93, -0.09), (1.0, -0.05), (1.0, 0.05), (0.93, 0.09), (0.84, 0.09), (0.8, 0.055), (0.34, 0.055), (0.26, 0.085), (0, 0.095)]
    return turned(prof, 28, lambda a, i: 1 + 0.018 * sin(a * 3 + 1) + 0.01 * sin(a * 7))


def coins(k, spots, r=0.075, mat='altin'):
    me = kept(('sikke', mat), coin)
    for at, rot in spots:
        k.put(me, mat, at, rot, r * k.r.uniform(0.9, 1.08))


def heap(k, n, rx, ry, height, at=(0, 0, 0), r=0.07, mat='altin'):
    """Coins lying as if poured."""
    spots = []
    x0, y0, z0 = at
    for _ in range(n):
        a, d = k.r.uniform(0, tau), k.r.random() ** 0.62
        x, y = cos(a) * d, sin(a) * d
        z = height * (1 - d ** 1.5) + k.j(0.02)
        spots.append(((x0 + x * rx, y0 + y * ry, z0 + z), (y * 0.9 * height / ry + k.j(0.4), -x * 0.9 * height / rx + k.j(0.4), k.j(3))))
    coins(k, spots, r, mat)


def mound(rx, ry, h, seed=1, n=28, rough=0.03):
    bm = bmesh.new()
    rings = []
    for i in range(n // 2 + 1):
        d = i / (n // 2)
        rings.append([bm.verts.new((cos(tau * k / n) * d * rx, sin(tau * k / n) * d * ry, h * (1 - d ** 1.6))) if i else None for k in range(n)])
    top = bm.verts.new((0, 0, h))
    for k in range(n):
        bm.faces.new((top, rings[1][k], rings[1][(k + 1) % n]))
        for i in range(1, n // 2):
            bm.faces.new((rings[i][k], rings[i + 1][k], rings[i + 1][(k + 1) % n], rings[i][(k + 1) % n]))
    ruffle(bm, rough, 6, seed)
    return mesh(bm)


def gem(n=6):
    return turned([(0, -1), (0.72, -0.1), (0.8, 0.12), (0.5, 0.5), (0, 0.5)], n)


def cloth(w, d, drop, seed=1, n=44, torn=0.5):
    """Lies on a table `w` by `d` and hangs over the front, frayed at the end."""
    bm = bmesh.new()
    q = random.Random(seed)
    m = int(n * (d + drop) / w) + 2
    end = [1 - torn * max(0, noise.noise(V((x * 0.33, seed, 0))) + 0.35 * q.random()) for x in range(n + 1)]
    grid = {}
    for i in range(n + 1):
        for j in range(m + 1):
            s = j / m * (d + drop)
            x = (i / n - 0.5) * w
            if s < d:
                p = V((x, d / 2 - s, 0.012 + 0.012 * noise.noise(V((x * 5, s * 5, seed)))))
            else:
                h = (s - d) / drop * drop * end[i]
                f = sin(x * 17 + seed) * 0.6 + sin(x * 31) * 0.3
                p = V((x * (1 - 0.06 * h), -d / 2 - 0.03 - 0.035 * (1 + f) * min(1, h * 4), -h))
            grid[i, j] = bm.verts.new(p)
    for i in range(n):
        for j in range(m):
            bm.faces.new((grid[i, j], grid[i + 1, j], grid[i + 1, j + 1], grid[i, j + 1]))
    return mesh(bm)


def blade(length, w, thick=0.016):
    """Points up, foot at 0."""
    bm = bmesh.new()
    rows = []
    for t in (0, 0.25, 0.5, 0.75, 0.88, 0.95):
        k = w * (1 - 0.25 * t) * (1 if t < 0.8 else (1 - t) / 0.2 * 0.95 + 0.05)
        rows.append([bm.verts.new(p) for p in ((-k, 0, t * length), (0, -thick, t * length), (k, 0, t * length), (0, thick, t * length))])
    tip = bm.verts.new((0, 0, length))
    for a, b in zip(rows, rows[1:]):
        for i in range(4):
            bm.faces.new((a[i], a[(i + 1) % 4], b[(i + 1) % 4], b[i]))
    for i in range(4):
        bm.faces.new((rows[-1][i], rows[-1][(i + 1) % 4], tip))
    bm.faces.new(rows[0])
    return mesh(bm)


def child(k, at, rot, size=1.0):
    """The same kit, but with its own place inside the thing."""
    c = object.__new__(Kit)
    c.name, c.c, c.r = k.name, k.c, k.r
    c.w = k.w @ Matrix.Translation(V(at)) @ Euler(rot).to_matrix().to_4x4() @ Matrix.Scale(size, 4)
    return c


def sword(k, at, rot, size=1.0, mat='celik', hilt='tunc'):
    c = child(k, at, rot, size)
    c.put(blade(0.92, 0.05), mat, smooth=False)
    c.put(tube(bend([(-0.21, 0, 0.045), (-0.12, 0, -0.005), (0, 0, 0), (0.12, 0, -0.005), (0.21, 0, 0.045)], 5), 0.021), hilt)
    c.put(turned([(0.02, -0.2), (0.026, -0.1), (0.02, 0)], 10), 'deri')
    c.put(ball(0.038, 2), hilt, (0, 0, -0.23))
    for s in (-1, 1):
        c.put(kept('pul', lambda: ball(0.03, 2)), hilt, (s * 0.215, 0, 0.05))


def spikes(k, pts, r, h, mat='demir'):
    for (x, y, z), rot in pts:
        k.put(turned([(r, 0), (r * 0.8, h * 0.2), (r * 0.25, h * 0.7), (0, h)], 8), mat, (x, y, z), rot)


RUNES = [
    [((-.5, -1), (-.5, 1)), ((-.5, 1), (.5, .3)), ((-.5, .2), (.5, -.5))],
    [((0, -1), (0, 1)), ((-.6, .4), (0, 1)), ((.6, .4), (0, 1)), ((-.45, -.4), (.45, -.4))],
    [((-.5, -1), (.5, 0)), ((.5, 0), (-.5, 1))],
    [((-.5, -1), (0, 1)), ((.5, -1), (0, 1)), ((-.28, -.1), (.28, -.1))],
    [((-.5, -1), (-.5, 1)), ((.5, -1), (.5, 1)), ((-.5, .5), (.5, -.5))],
    [((0, -1), (0, 1)), ((0, 0), (.55, .7)), ((0, 0), (-.55, -.7))],
    [((-.5, 0), (0, 1)), ((0, 1), (.5, 0)), ((.5, 0), (0, -1)), ((0, -1), (-.5, 0))],
]

def rune(k, i, at, rot, size, mat, r=0.13):
    """Strokes in the x z plane."""
    c = child(k, at, rot, size)
    for (a, b) in RUNES[i % len(RUNES)]:
        a, b = V((a[0], 0, a[1])), V((b[0], 0, b[1]))
        c.put(tube([a, a.lerp(b, .5), b], r, 6, lambda t: 1 - 0.35 * t), mat)

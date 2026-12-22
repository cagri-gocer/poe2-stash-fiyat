"""Hideout'un on iki nesnesi ve zemini."""
from parca import *


def stash(k):
    """An iron-bound coffer that somebody forced open."""
    W, D, H = 1.96, 1.2, 0.74
    k.put(block(W + 0.24, D + 0.24, 0.12, 0.012, 3, 0.1), 'kara', (0, 0, 0.06))
    base = 0.14
    # Planks, front, back and sides.
    for i in range(4):
        z = base + 0.09 + i * 0.178
        for y in (-D / 2, D / 2):
            k.put(block(W - 0.05, 0.07, 0.172, 0.006, i * 5 + 1, 0.12, 0.014), 'ahsap', (k.j(0.006), y + k.j(0.008), z), (0, k.j(0.006), 0))
        for x in (-W / 2, W / 2):
            k.put(block(D - 0.05, 0.07, 0.172, 0.006, i * 5 + 2, 0.12, 0.014), 'ahsap', (x, 0, z), (0, 0, pi / 2))
    k.put(mesh(cube(W - 0.1, D - 0.1, 0.05)), 'ahsap', (0, 0, base + 0.02))
    rim = base + H
    for y in (-D / 2, D / 2):
        k.put(mesh(cube(W + 0.09, 0.12, 0.075)), 'demir', (0, y, rim), bevel=0.012)
        k.put(mesh(cube(W + 0.09, 0.115, 0.09)), 'demir', (0, y, base + 0.035), bevel=0.012)
    for x in (-W / 2, W / 2):
        k.put(mesh(cube(0.12, D + 0.09, 0.075)), 'demir', (x, 0, rim), bevel=0.012)
        k.put(mesh(cube(0.115, D + 0.09, 0.09)), 'demir', (x, 0, base + 0.035), bevel=0.012)
        for y in (-D / 2, D / 2):
            # Corner posts with claws for feet and a spike on top.
            k.put(mesh(cube(0.15, 0.15, H)), 'demir', (x, y, base + H / 2), bevel=0.02)
            k.put(tube(bend([(x, y, 0.2), (x * 1.06, y * 1.1, 0.14), (x * 1.11, y * 1.2, 0.07), (x * 1.2, y * 1.36, 0.02)]), 0.075, 10, lambda t: 1.1 - 0.75 * t), 'demir')
            for z in (0.3, 0.52, 0.74):
                k.put(kept('civi', lambda: ball(0.032, 2)), 'tunc', (x + (0.075 if x > 0 else -0.075), y * 1.0 - 0.0, z))
                if y < 0:
                    k.put(kept('civi', lambda: ball(0.032, 2)), 'tunc', (x, y - 0.075, z))
    # Bands with gothic tips, each with a row of nails.
    for x in (-0.5, 0.5):
        pts = [(-0.085, 0), (-0.085, 0.52), (-0.13, 0.57), (-0.06, 0.6), (0, 0.7), (0.06, 0.6), (0.13, 0.57), (0.085, 0.52), (0.085, 0)]
        k.put(mesh(prism(pts, 0.04)), 'demir', (x, -D / 2 - 0.045, base + 0.02), bevel=0.01)
        for z in (0.12, 0.3, 0.48):
            k.put(kept('civi', lambda: ball(0.032, 2)), 'tunc', (x, -D / 2 - 0.068, base + z))
    # Lock: a shield with a skull that holds the ring.
    pts = [(-0.24, 0.2), (0, 0.27), (0.24, 0.2), (0.21, -0.08), (0, -0.3), (-0.21, -0.08)]
    k.put(mesh(prism(pts, 0.06)), 'tunc', (0, -D / 2 - 0.06, base + 0.47), bevel=0.016)
    skull(k, (0, -D / 2 - 0.12, base + 0.54), 0.15, (0.12, 0, 0), 'gumus')
    k.put(ring(0.12, 0.02), 'demir', (0, -D / 2 - 0.2, base + 0.27), (pi / 2 - 0.25, 0, 0))
    # The lid, thrown back; its hollow side looks at us.
    c = child(k, (0, D / 2 + 0.02, rim + 0.03), (-1.22, 0, 0))
    R = D / 2
    for i in range(7):
        a = pi * (i + 0.5) / 7
        c.put(block(W - 0.06, 0.07, 2 * R * sin(pi / 14) * 0.98, 0.006, i + 40, 0.13, 0.012), 'ahsap', (0, -R - cos(a) * R, sin(a) * R * 0.92), (pi / 2 - a + pi / 2, 0, 0))
    for x in (-W / 2, -0.5, 0.5, W / 2):
        arc = [(0, -R - cos(pi * t / 18) * R * 1.05, sin(pi * t / 18) * R * 0.99) for t in range(19)]
        c.put(tube(arc, 0.062, 4), 'demir', (x, 0, 0), bevel=0.01, smooth=False)
    for x in (-W / 2 + 0.03, W / 2 - 0.03):
        pts = [(-cos(pi * t / 16) * R, sin(pi * t / 16) * R * 0.92) for t in range(17)]
        c.put(mesh(prism(pts, 0.05)), 'ahsap', (x, -R, 0), (0, 0, pi / 2))
    for y in (0, -2 * R):
        c.put(mesh(cube(W + 0.06, 0.08, 0.07)), 'demir', (0, y, 0), bevel=0.012)
    # What is in it.
    k.put(mound(0.9, 0.52, 0.2, 4), 'altin', (0, 0, base + H - 0.2))
    heap(k, 520, 0.88, 0.5, 0.24, (0, -0.02, base + H - 0.17), 0.062)
    for i in range(16):
        a = k.r.uniform(0, tau)
        coins(k, [((-0.55 + cos(a) * 0.3 * k.r.random(), -D / 2 - 0.28 + sin(a) * 0.12, 0.02), (k.j(0.3), k.j(0.3), 0))], 0.062)
    for x, y, c_ in ((-0.55, -0.22, (1, 0.12, 0.05)), (0.42, -0.3, (0.1, 0.55, 1)), (0.05, 0.05, (0.35, 1, 0.25)), (0.68, 0.0, (1, 0.12, 0.05))):
        k.put(kept('tas gem', gem), glow('stash', c_, 1.6, f'gem{c_}', 'gem'), (x, y, 1.0), (0.5, 0.3, x * 4), 0.075, smooth=False)
    sword(k, (0.5, 0.12, 0.62), (0.12, 0.42, 0.5), 0.95)
    # A goblet and a crown lying in the gold.
    k.put(turned([(0.09, 0), (0.09, 0.015), (0.022, 0.04), (0.022, 0.13), (0.08, 0.17), (0.1, 0.28), (0.088, 0.28), (0.07, 0.18), (0, 0.17)], 24), 'altin', (-0.2, -0.15, 0.98), (0.5, -0.7, 0))
    c = child(k, (0.18, -0.25, 1.02), (0.45, 0.25, 0.3))
    c.put(turned([(0.15, 0), (0.16, 0.01), (0.16, 0.06), (0.148, 0.06), (0.14, 0)], 28), 'altin')
    spikes(c, [((cos(tau * i / 7) * 0.153, sin(tau * i / 7) * 0.153, 0.05), (0, 0, 0)) for i in range(7)], 0.028, 0.12, 'altin')
    chain(k, [(-0.98, -0.62, 0.8), (-0.75, -0.72, 0.42), (-0.42, -0.72, 0.36), (-0.2, -0.7, 0.62)], 0.036)
    candle(k, (1.12, -0.62, 0), 0.05, 0.22)
    candle(k, (1.25, -0.48, 0), 0.042, 0.12)
    skull(k, (-1.2, -0.45, 0.13), 0.16, (-0.1, 0.12, 0.5))


def harita(k):
    """The gate: a split gothic arch that still holds a world."""
    for R, z, h, s in ((1.78, 0.0, 0.2, 1), (1.42, 0.2, 0.17, 2), (1.06, 0.37, 0.16, 3)):
        n = int(R * 11)
        for i in range(n):
            if k.r.random() < 0.05 and R > 1.5:
                continue
            a0, a1 = tau * i / n + 0.012 / R, tau * (i + 1) / n - 0.012 / R
            pts = [(r * sin(a0 + (a1 - a0) * t), r * cos(a0 + (a1 - a0) * t)) for r, ts in ((R, (0, 0.5, 1)), (R - 0.44, (1, 0.5, 0))) for t in ts]
            bm = prism(pts, h)
            bmesh.ops.rotate(bm, cent=(0, 0, 0), matrix=Matrix.Rotation(pi / 2, 3, 'X'), verts=bm.verts)
            bmesh.ops.bevel(bm, geom=bm.edges[:], offset=0.02, segments=1, affect='EDGES')
            refine(bm, 0.13); ruffle(bm, 0.012, 4, i + s * 50)
            k.put(mesh(bm), 'kara' if s == 2 else 'tas', (0, 0, z + h / 2 + k.j(0.008)), (k.j(0.01), k.j(0.01), 0))
        k.put(turned([(R - 0.1, 0), (R - 0.1, h - 0.02), (0, h - 0.02)], 48), 'toprak', (0, 0, z))
    # A ring of signs that shines.
    mat = glow('harita', (0.1, 0.62, 1.0), 2.6, 'rune')
    k.put(ring(1.24, 0.012, 80, 6), mat, (0, 0, 0.375))
    k.put(ring(0.9, 0.02, 64), 'tunc', (0, 0, 0.535))
    for i in range(18):
        a = tau * i / 18
        c = child(k, (sin(a) * 1.6, -cos(a) * 1.6, 0.208), (0, 0, a))
        rune(child(c, (0, 0, 0), (-pi / 2, 0, 0)), i, (0, 0, 0), (0, 0, 0), 0.062, mat, 0.15)
    gate = child(k, (0, 0.35, 0.5), (0, 0, 0))
    # The arch out of single stones, the outer one with thorns of iron.
    path, top = ogive(0.8, 1.25, 0.0, 16, 1.5)
    full = [V((x, 0, z)) for x, z in bend2(path)]
    run, n = 0.0, 0
    last = full[0]
    stones = []
    for a, b in zip(full, full[1:]):
        run += (b - a).length
        if run > 0.27:
            stones.append((last, b)); last, run = b, 0.0
    stones.append((last, full[-1]))
    for i, (a, b) in enumerate(stones):
        m, d = (a + b) / 2, (b - a)
        out = V((d.z, 0, -d.x)).normalized() * -1
        ang = -math.atan2(d.z, d.x)
        wide = 0.34 + 0.05 * (i % 2)
        gate.put(block(d.length * 0.97, 0.42 - 0.04 * (i % 2), wide, 0.02, i + 9, 0.08, 0.03), 'kara', m + out * 0.13 + V((0, k.j(0.015), 0)), (k.j(0.02), ang + k.j(0.02), 0))
        if i % 2 and 0 < i < len(stones) - 1:
            gate.put(turned([(0.06, 0), (0.045, 0.08), (0.012, 0.3), (0, 0.36)], 8), 'demir', m + out * 0.28, (0, math.atan2(out.x, out.z), 0))
    inner, _ = ogive(0.7, 1.25, 0.0, 16, 1.5)
    gate.put(swept(inner, [(-0.035, -0.1), (0.035, -0.1), (0.035, 0.1), (-0.035, 0.1)]) and mesh(swept(inner, [(-0.035, -0.12), (0.03, -0.09), (0.03, 0.09), (-0.035, 0.12)])), 'tunc')
    # Side towers with spires.
    for s in (-1, 1):
        t = child(gate, (s * 1.12, 0.05, 0), (0, 0, 0))
        t.put(block(0.4, 0.46, 1.3, 0.02, 60 + s, 0.09), 'kara', (0, 0, 0.62))
        t.put(block(0.5, 0.54, 0.12, 0.012, 62 + s, 0.09), 'tas', (0, 0, 1.3))
        t.put(block(0.28, 0.32, 0.5, 0.015, 64 + s, 0.09), 'kara', (0, 0, 1.6))
        h = 1.05 if s < 0 else 0.55
        t.put(turned([(0.24, 0), (0.2, 0.06), (0.06, h * 0.8), (0.03, h)], 4), 'kara', (0, 0, 1.84), (0, 0, pi / 4), smooth=False)
        if s < 0:
            spikes(t, [((0, 0, 2.86), (0, 0, 0))], 0.045, 0.3)
        arch, _ = ogive(0.1, 0.62, 0.2, 8)
        t.put(mesh(swept(arch, [(-0.02, -0.03), (0.02, -0.03), (0.02, 0.03), (-0.02, 0.03)])), 'tas', (0, -0.235, 0.1))
        skull(t, (0, -0.27, 0.62), 0.12)
        chain(k, [(s * 1.12, 0.12, 1.85), (s * 1.3, -0.3, 1.0), (s * 1.42, -0.62, 0.55)], 0.045)
    # The way through.
    pts, _ = ogive(0.72, 1.25, 0.0, 20, 1.5)
    k.put(mesh(prism(pts, 0.02)), glow('harita', (0.03, 0.36, 1.0), 2.0, 'gecit', 'swirl'), (0, 0.35, 1.72 + 0.0 - 1.22 + 0.0), smooth=False).data.transform(Matrix.Translation(V((0, 0, 0))))
    # Splinters that float in front of it.
    for i in range(16):
        a = k.r.uniform(0, tau); d = k.r.uniform(0.85, 1.35)
        k.put(rock(k.r.uniform(0.03, 0.09), i + 5, 0.9, 2), 'kara', (cos(a) * d * 0.9, 0.0 + k.j(0.25), 1.9 + sin(a) * d * 1.05), (k.j(3), k.j(3), k.j(3)))
    # Posts around the dais, each with a cold flame.
    for i in range(6):
        a = i / 6 * tau + 0.52
        x, y = sin(a) * 1.56, -cos(a) * 1.56
        if y > 0.9:
            continue
        k.put(turned([(0.13, 0), (0.15, 0.04), (0.08, 0.1), (0.06, 0.34), (0.1, 0.42), (0.15, 0.5), (0.13, 0.5), (0.06, 0.45), (0, 0.45)], 8), 'demir', (x, y, 0.19), smooth=False)
        spikes(k, [((x + cos(t) * 0.13, y + sin(t) * 0.13, 0.66), (0, 0, 0)) for t in (0.3, 1.87, 3.44, 5.0)], 0.02, 0.13)
        flame(k, (x, y, 0.66), 0.105, (0.12, 0.6, 1.0), 5)


def bend2(path):
    return path


def fiyat(k):
    """A judge's scales on an old altar."""
    k.put(block(2.0, 1.16, 0.15, 0.014, 4, 0.1, 0.03), 'tas', (0, 0, 0.72))
    k.put(block(1.8, 0.98, 0.08, 0.01, 6, 0.1, 0.02), 'kara', (0, 0, 0.61))
    for x in (-0.68, 0.68):
        k.put(block(0.34, 0.78, 0.52, 0.018, 8 + x, 0.09), 'kara', (x, 0, 0.32))
        skull(k, (x, -0.42, 0.36), 0.14)
    k.put(block(1.9, 1.05, 0.08, 0.012, 9, 0.1), 'tas', (0, 0, 0.04))
    k.put(cloth(0.74, 1.12, 0.52, 3), 'kumas', (0, -0.03, 0.8))
    s = child(k, (0, 0, 0.81), (0, 0, 0))
    s.put(turned([(0.3, 0), (0.31, 0.04), (0.24, 0.07), (0.2, 0.12), (0.08, 0.17), (0.055, 0.24), (0.075, 0.3), (0.04, 0.36), (0.034, 0.7), (0.06, 0.75), (0.034, 0.8), (0.028, 1.06), (0.055, 1.1), (0.02, 1.16)], 28), 'tunc')
    for i in range(4):
        a = i * pi / 2 + pi / 4
        s.put(tube(bend([(cos(a) * 0.05, sin(a) * 0.05, 0.42), (cos(a) * 0.14, sin(a) * 0.14, 0.32), (cos(a) * 0.12, sin(a) * 0.12, 0.2), (cos(a) * 0.2, sin(a) * 0.2, 0.12)]), 0.018, 6), 'demir')
    skull(s, (0, -0.02, 1.25), 0.13, (0, 0, 0), 'gumus')
    spikes(s, [((x, 0.03, 1.31), (0, x * 5, 0)) for x in (-0.09, -0.045, 0, 0.045, 0.09)], 0.018, 0.15, 'altin')
    l, r = V((-0.66, 0, 0.93)), V((0.66, 0, 1.13))
    m = (l + r) / 2
    s.put(tube(bend([l + V((0, 0, 0.05)), l * 0.55 + r * 0.0 + V((0, 0, 0.46)), m + V((0, 0, 0.03)), r * 0.55 + V((0, 0, 0.48)), r + V((0, 0, 0.05))]), 0.032, 8, lambda t: 0.7 + 0.8 * (1 - abs(2 * t - 1))), 'tunc')
    for e, load in ((l, True), (r, False)):
        s.put(kept('kanca', lambda: ring(0.04, 0.012, 16, 6)), 'demir', e, (pi / 2, 0, 0))
        pan = e - V((0, 0, 0.56))
        for i in range(3):
            a = i * tau / 3 + 0.5
            chain(s, [e, e.lerp(pan + V((sin(a) * 0.26, cos(a) * 0.26, 0.02)), 0.5), pan + V((sin(a) * 0.26, cos(a) * 0.26, 0.02))], 0.017, 'tunc')
        s.put(turned([(0, -0.11), (0.1, -0.1), (0.2, -0.055), (0.275, 0.015), (0.285, 0.02), (0.262, 0.02), (0.19, -0.04), (0, -0.085)], 32), 'tunc', pan)
        if load:
            heap(s, 46, 0.19, 0.19, 0.1, tuple(pan + V((0, 0, -0.03))), 0.05)
        else:
            s.put(gem(7), glow('fiyat', (1, 0.2, 0.03), 2.6, 'tas', 'gem'), pan + V((0, 0, 0.09)), (0.25, 0.1, 0.4), 0.14, smooth=False)
    candle(k, (-0.84, 0.32, 0.8), 0.05, 0.25)
    candle(k, (-0.7, 0.42, 0.8), 0.045, 0.15)
    candle(k, (0.86, 0.36, 0.8), 0.05, 0.18)
    k.put(rolled(0.5, 0.045), 'kagit', (0.66, -0.32, 0.845), (0, 0, 0.35))
    heap(k, 9, 0.16, 0.1, 0.02, (-0.62, -0.38, 0.81), 0.05)


def rolled(l, r):
    pts = [(cos(t * 0.5) * r * (0.35 + t / 40), sin(t * 0.5) * r * (0.35 + t / 40)) for t in range(27)]
    bm = swept(pts, [(-0.003, -l / 2), (0.003, -l / 2), (0.003, l / 2), (-0.003, l / 2)])
    me = mesh(bm); me.transform(Matrix.Rotation(pi / 2, 4, 'Z'))
    return me


def ara(k):
    """A seeing stone in a dead hand."""
    k.put(turned([(0.72, 0), (0.7, 0.13), (0.6, 0.15), (0.58, 0.27), (0.46, 0.3)], 8), 'tas', (0, 0, 0), (0, 0, pi / 8), smooth=False, bevel=0.02)
    k.put(turned([(0.36, 0.28), (0.3, 0.36), (0.2, 0.46), (0.18, 0.7), (0.24, 0.8), (0.33, 0.86), (0.33, 0.92), (0, 0.92)], 8), 'kara', (0, 0, 0), (0, 0, pi / 8), smooth=False, bevel=0.015)
    for i in range(4):
        a = i * pi / 2 + pi / 4
        skull(k, (cos(a) * 0.36, sin(a) * 0.36, 0.42), 0.12, (0, 0, a + pi / 2))
    z = 1.36
    # Five fingers out of old bronze close around it.
    for i in range(5):
        a = i * tau / 5 + 0.35
        d = V((cos(a), sin(a), 0))
        p = [d * 0.2 + V((0, 0, 0.88)), d * 0.42 + V((0, 0, 0.98)), d * 0.5 + V((0, 0, 1.2)), d * 0.475 + V((0, 0, 1.42)), d * 0.36 + V((0, 0, 1.63))]
        k.put(tube(bend(p, 6), 0.05, 8, lambda t: (1.15 - 0.95 * t) * (1 + 0.25 * abs(sin(t * pi * 3)))), 'demir')
        for q in p[1:4]:
            k.put(kept('bogum', lambda: ball(0.058, 2)), 'demir', q)
    k.put(ball(0.425, 5), glow('ara', (0.3, 0.06, 1.0), 3.2, 'kure', 'smoke'), (0, 0, z))
    for tilt, R, m in ((0.45, 0.66, 'altin'), (-0.75, 0.6, 'tunc')):
        c = child(k, (0, 0, z), (0.25, tilt, 0))
        c.put(ring(R, 0.02, 72, 8), m)
        for i in range(24):
            c.put(kept('cizik', lambda: mesh(cube(0.06, 0.012, 0.05))), m, (cos(tau * i / 24) * R, sin(tau * i / 24) * R, 0), (0, 0, tau * i / 24))
        c.put(ball(0.05, 2), 'altin', (R * cos(4.2), R * sin(4.2), 0))
    for x, y, h in ((-0.62, -0.42, 0.24), (-0.76, -0.24, 0.13), (0.7, -0.36, 0.18)):
        candle(k, (x, y, 0), 0.048, h, (0.62, 0.3, 1.0))
    book(k, (0.42, -0.66, 0.0), 0.3, 0.4)
    book(k, (0.4, -0.64, 0.085), 0.26, -0.2)


def book(k, at, s, turn, mat='deri'):
    c = child(k, at, (0, 0, turn), s / 0.3)
    c.put(mesh(cube(0.3, 0.4, 0.055)), 'kagit', (0, 0, 0.042))
    for z in (0.008, 0.077):
        c.put(mesh(cube(0.33, 0.43, 0.014)), mat, (0.005, 0, z), bevel=0.004)
    c.put(tube([(-0.16, -0.215, 0.042), (-0.16, 0, 0.042), (-0.16, 0.215, 0.042)], 0.041, 10), mat)
    for x in (-0.14, 0.15):
        for y in (-0.19, 0.19):
            c.put(mesh(cube(0.05, 0.05, 0.022)), 'tunc', (x, y, 0.078), bevel=0.004)


def piyasa(k):
    """The money changer's stone: towers like the bars of a chart."""
    k.put(block(2.05, 1.5, 0.12, 0.014, 2, 0.1), 'kara', (0, 0, 0.06))
    k.put(turned([(0.98, 0.1), (0.98, 0.2), (0.93, 0.24), (0, 0.24)], 40), 'tas', (0, 0, 0), bevel=0.01)
    k.put(ring(0.84, 0.014, 64, 6), 'tunc', (0, 0, 0.243))
    z0, me = 0.25, coin()
    for x, y, n, m in ((-0.66, 0.14, 9, 'tunc'), (-0.3, 0.36, 19, 'altin'), (0.08, 0.42, 14, 'gumus'), (0.6, 0.16, 27, 'altin'), (-0.36, -0.28, 6, 'gumus'), (0.06, -0.22, 11, 'altin'), (-0.02, 0.08, 4, 'tunc'), (0.36, -0.1, 7, 'gumus')):
        z = z0
        for i in range(n):
            k.put(kept(('kalin', m), lambda: thick()), m if k.r.random() < 0.85 else 'tunc', (x + k.j(0.03) + 0.0025 * i * sin(x * 9), y + k.j(0.03), z + 0.024), (k.j(0.05), k.j(0.05), k.j(3)), 0.165 * k.r.uniform(0.93, 1.05))
            z += 0.044
        if n > 24:
            # The tallest one carries a soul in a cage.
            k.put(gem(6), glow('piyasa', (0.08, 1.0, 0.16), 3.0, 'ruh', 'gem'), (x, y, z + 0.17), (0.1, 0, 0.3), 0.13, smooth=False)
            for i in range(4):
                a = i * pi / 2 + 0.4
                k.put(tube(bend([(x + cos(a) * 0.12, y + sin(a) * 0.12, z), (x + cos(a) * 0.17, y + sin(a) * 0.17, z + 0.16), (x + cos(a) * 0.1, y + sin(a) * 0.1, z + 0.32), (x, y, z + 0.38)]), 0.013, 6), 'demir')
    heap(k, 90, 0.55, 0.24, 0.05, (0.35, -0.55, 0.24), 0.07)
    heap(k, 40, 0.5, 0.2, 0.03, (-0.4, -0.72, 0.12), 0.07, 'tunc')
    # A purse that has burst.
    c = child(k, (-0.72, -0.4, 0.24), (0.1, 0.5, 0.5))
    c.put(turned([(0, 0), (0.16, 0.01), (0.23, 0.1), (0.21, 0.22), (0.1, 0.31), (0.075, 0.34), (0.13, 0.42), (0.11, 0.42), (0.05, 0.34)], 40, lambda a, i: 1 + 0.07 * sin(a * 9) * (i > 2)), 'deri')
    c.put(ring(0.088, 0.014, 24, 6), 'kumas', (0, 0, 0.33))
    skull(k, (0.86, -0.52, 0.27), 0.15, (0, 0, -0.5))
    candle(k, (-0.86, 0.42, 0.12), 0.05, 0.3, (0.35, 1.0, 0.4))
    candle(k, (0.92, 0.45, 0.12), 0.046, 0.18, (0.35, 1.0, 0.4))


def thick():
    me = coin()
    me.transform(Matrix.Diagonal((1, 1, 1.45, 1)))
    return me


def ticaret(k):
    """Offers nailed to what was once a gallows."""
    for x in (-1.0, 1.0):
        k.put(block(2.25, 0.17, 0.17, 0.014, 11 + x, 0.09, 0.02), 'eski', (x, 0, 1.1), (0, pi / 2 + x * 0.02, 0))
        for i in range(5):
            a = i * tau / 5 + x
            k.put(rock(k.r.uniform(0.11, 0.18), i + 30 + int(x), 0.7), 'kara', (x + cos(a) * 0.2, sin(a) * 0.18, 0.06), (0, 0, a))
        for z in (0.5, 1.95):
            k.put(mesh(cube(0.205, 0.205, 0.07)), 'demir', (x, 0, z), bevel=0.01)
        k.put(tube([(x, 0, 2.0), (x * 0.86, 0, 2.12), (x * 0.68, 0, 2.27)], 0.05, 4), 'eski', smooth=False)
    k.put(block(2.7, 0.19, 0.17, 0.014, 15, 0.09, 0.02), 'eski', (0, 0, 2.27), (0, 0.025, 0))
    for i in range(6):
        z = 0.82 + i * 0.205
        k.put(block(1.88 + k.j(0.08), 0.06, 0.192, 0.01, i + 20, 0.1, 0.012), 'eski', (k.j(0.03), -0.02 + k.j(0.012), z), (0, k.j(0.022), 0))
    # Roof of shingles against the rain.
    for s in (-1, 1):
        for i in range(12):
            k.put(block(0.23, 0.42, 0.035, 0.007, i + 70, 0.1, 0.008), 'ahsap', (-1.21 + i * 0.22 + k.j(0.01), s * 0.17, 2.44 + k.j(0.012)), (-s * 0.55 + k.j(0.05), k.j(0.05), k.j(0.05)))
    notes = [(-0.62, 1.55, 0.36, 0.44, 0.08), (-0.12, 1.62, 0.32, 0.4, -0.07), (0.42, 1.52, 0.44, 0.5, 0.05), (-0.5, 1.02, 0.42, 0.42, -0.1), (0.1, 1.06, 0.34, 0.44, 0.12), (0.66, 1.0, 0.32, 0.36, -0.05)]
    for i, (x, z, w, h, t) in enumerate(notes):
        c = child(k, (x, -0.075, z), (0, t, 0))
        c.put(note(w, h, i), 'kagit')
        for j in range(5):
            l = w * (0.66 if j < 4 else 0.35)
            c.put(mesh(cube(l * k.r.uniform(0.8, 1), 0.004, 0.012)), 'murekkep', (-w * 0.03, -0.022, h * (0.2 - j * 0.11)))
        if i % 3 == 1:
            d = child(c, (0, -0.02, h * 0.36), (pi / 2 - 0.25, 0, 0.2), 0.36)
            d.put(blade(0.6, 0.05), 'celik', (0, 0, 0.0), (pi, 0, 0), smooth=False)
            d.put(mesh(cube(0.24, 0.04, 0.04)), 'tunc', (0, 0, 0.0), bevel=0.01)
            d.put(turned([(0.03, 0), (0.035, 0.12), (0.025, 0.22), (0.05, 0.26), (0, 0.3)], 10), 'deri')
        else:
            c.put(turned([(0, -0.012), (0.05, -0.012), (0.054, 0.0), (0.045, 0.012), (0, 0.008)], 18, lambda a, i: 1 + 0.09 * sin(a * 5)), 'muhur', (w * 0.24, -0.024, -h * 0.34), (pi / 2, 0, 0))
            c.put(kept('civi', lambda: ball(0.032, 2)), 'demir', (0, -0.02, h * 0.42))
    skull(k, (0, -0.2, 2.18), 0.17, (0.1, 0.06, 0))
    for x, l in ((-1.22, 0.42), (1.22, 0.3)):
        chain(k, [(x, -0.02, 2.22), (x, -0.02, 2.22 - l / 2), (x, -0.02, 2.22 - l)], 0.032)
        lantern(k, (x, -0.02, 2.22 - l - 0.36), 0.95, (1.0, 0.4, 0.1))


def note(w, h, seed):
    bm = bmesh.new()
    n, q = 14, random.Random(seed)
    g = {}
    for i in range(n + 1):
        for j in range(n + 1):
            x, z = i / n - 0.5, j / n - 0.5
            rag = 1 + (0.05 * q.uniform(-1, 0.4) if i in (0, n) or j in (0, n) else 0)
            curl = 0.16 * max(0, -z - 0.22) ** 1.4 + 0.09 * max(0, abs(x) - 0.3)
            g[i, j] = bm.verts.new((x * w * rag, -0.01 - curl * 0.8 - 0.008 * noise.noise(V((x * 5, z * 5, seed))), z * h * rag))
    for i in range(n):
        for j in range(n):
            bm.faces.new((g[i, j], g[i + 1, j], g[i + 1, j + 1], g[i, j + 1]))
    return mesh(bm)


def lantern(k, at, s, colour):
    c = child(k, at, (0, 0, 0.4), s)
    c.put(turned([(0.13, 0), (0.14, 0.02), (0.12, 0.05), (0, 0.05)], 6), 'demir', smooth=False)
    c.put(turned([(0.15, 0.27), (0.14, 0.3), (0.05, 0.37), (0.02, 0.4)], 6), 'demir', smooth=False)
    for i in range(6):
        a = i * tau / 6
        c.put(tube([(cos(a) * 0.115, sin(a) * 0.115, 0.03), (cos(a) * 0.125, sin(a) * 0.125, 0.15), (cos(a) * 0.13, sin(a) * 0.13, 0.28)], 0.011, 5), 'demir')
    c.put(ring(0.03, 0.008, 14, 5), 'demir', (0, 0, 0.42), (pi / 2, 0, 0))
    flame(c, (0, 0, 0.06), 0.1, colour)


def kayit(k):
    """A tall mirror that shows the last moment."""
    path, top = ogive(0.56, 1.42, 0.42, 16, 1.45)
    loop = path
    k.put(mesh(prism(loop, 0.03)), glow('kayit', (0.2, 0.42, 1.0), 0.85, 'cam', 'swirl'), (0, 0, 0), smooth=False)
    for off, sec, m in ((0, [(-0.06, -0.09), (0.0, -0.13), (0.06, -0.09), (0.075, 0.06), (-0.06, 0.06)], 'gumus'), (0.1, [(-0.03, -0.06), (0.03, -0.06), (0.03, 0.06), (-0.03, 0.06)], 'demir')):
        p, t = ogive(0.6 + off, 1.42, 0.40 - off, 16, 1.45)
        k.put(mesh(swept(p + [(0.0, 0.4 - off)], sec, True)), m, bevel=0.006)
    # Thorns grow along the frame.
    p, t = ogive(0.7, 1.42, 0.45, 9, 1.45)
    for i, ((x0, z0), (x1, z1)) in enumerate(zip(p, p[1:])):
        n = 5 if i in (0, len(p) - 2) else 1
        for j in range(n):
            f = (j + 0.5) / n
            x, z = x0 + (x1 - x0) * f, z0 + (z1 - z0) * f
            dx, dz = x1 - x0, z1 - z0
            ang = math.atan2(-dz, dx) if dx > 0 or dz < 0 else math.atan2(-dz, dx)
            k.put(turned([(0.035, 0), (0.028, 0.05), (0, 0.2)], 7), 'demir', (x, 0, z), (0, math.atan2(-dz, dx) + (0.4 if j % 2 else 0.1), 0))
    # Two wings of bone at the top and a skull that guards it.
    skull(k, (0, -0.12, top + 0.13), 0.2, (0.15, 0, 0), 'gumus')
    for s in (-1, 1):
        k.put(tube(bend([(s * 0.1, 0.0, top + 0.0), (s * 0.3, 0.0, top + 0.2), (s * 0.62, 0.0, top + 0.26), (s * 0.8, 0.0, top + 0.16)]), 0.05, 8, lambda t: 1.15 - 0.7 * t), 'gumus')
        for i in range(8):
            t = i / 7
            a = s * (2.95 - 1.05 * t)
            k.put(blade(0.46 + 0.2 * sin(t * 2.6), 0.062, 0.018), 'gumus', (s * (0.2 + 0.58 * t), -0.02 - 0.012 * (i % 2), top + 0.17 + 0.1 * sin(t * 2.8)), (0.06, a, 0), smooth=False)
        # Feet.
        x = s * 0.72
        k.put(tube([(x, 0, 0.12), (x, 0, 0.9), (x, 0, 1.4)], 0.05, 8), 'demir')
        for z in (0.45, 0.95, 1.4):
            k.put(ball(0.075, 3), 'tunc', (x, 0, z))
        spikes(k, [((x, 0, 1.44), (0, 0, 0))], 0.05, 0.24)
        k.put(tube(bend([(x, -0.5, 0.03), (x, -0.4, 0.1), (x, -0.16, 0.16), (x, 0, 0.3), (x, 0.16, 0.16), (x, 0.4, 0.1), (x, 0.5, 0.03)]), 0.05, 8), 'demir')
        for i, y in enumerate((-0.42, -0.6)):
            candle(k, (s * (0.92 + 0.13 * i), y, 0), 0.05, 0.3 - 0.13 * i, (0.4, 0.62, 1.0))
    k.put(mesh(cube(1.36, 0.07, 0.08)), 'demir', (0, 0, 0.3), bevel=0.012)
    # The glass is cracked.
    for pts in ([(0.5, 1.75), (0.26, 1.52), (0.05, 1.46)], [(0.26, 1.52), (0.3, 1.2), (0.16, 0.95)], [(0.26, 1.52), (0.08, 1.75)]):
        k.put(tube([(x, -0.02, z) for x, z in pts], 0.007, 4), 'kara')


def regex(k):
    """A stone that was written on before there were letters."""
    k.put(block(1.62, 1.5, 0.16, 0.02, 3, 0.1), 'tas', (0, 0, 0.08))
    k.put(block(1.24, 1.12, 0.16, 0.02, 5, 0.1), 'kara', (0.02, 0.02, 0.23), (0, 0, 0.05))
    c = child(k, (0, 0, 0.3), (0.03, 0.045, 0))
    # Four sides, narrower to the top, the tip broken off.
    bm = bmesh.new()
    rows = []
    for z, w in ((0, 0.47), (0.8, 0.42), (1.6, 0.36), (2.1, 0.32), (2.28, 0.27)):
        rows.append([bm.verts.new((x * w, y * w * 0.86, z)) for x, y in ((-1, -1), (1, -1), (1, 1), (-1, 1))])
    a = bm.verts.new((-0.1, 0.03, 2.78)); b = bm.verts.new((0.07, 0.0, 2.6))
    for p, q in zip(rows, rows[1:]):
        for i in range(4):
            bm.faces.new((p[i], p[(i + 1) % 4], q[(i + 1) % 4], q[i]))
    t = rows[-1]
    for f in ((t[0], t[1], b, a), (t[1], t[2], b), (t[2], t[3], a, b), (t[3], t[0], a), rows[0][::-1]):
        bm.faces.new(f)
    bmesh.ops.bevel(bm, geom=bm.edges[:], offset=0.025, segments=1, affect='EDGES')
    refine(bm, 0.075); ruffle(bm, 0.026, 2.6, 8)
    c.put(mesh(bm), 'kara')
    mat = glow('regex', (0.05, 1.0, 0.5), 3.0, 'rune')
    for i, z in enumerate((0.42, 0.86, 1.28, 1.68, 2.02)):
        w = 0.47 - z * 0.07
        lean = 0.058
        rune(c, i, (0.0 + k.j(0.02), -w * 0.86 - 0.03, z), (-lean, 0, 0), 0.155 - i * 0.008, mat, 0.12)
        rune(c, i + 3, (-w - 0.022, 0, z - 0.06), (0, lean, -pi / 2), 0.15 - i * 0.008, mat, 0.09)
    # Chains keep it where it is.
    for z, d in ((0.68, 0.03), (1.5, 0.0)):
        w = 0.5 - z * 0.075
        h = w * 0.88
        chain(c, [(-w, h, z + 0.08), (-w - 0.03, 0, z + 0.03), (-w, -h - 0.02, z - 0.02), (0, -h - 0.05, z - 0.09), (w, -h - 0.02, z - 0.02), (w + 0.03, 0, z + 0.05), (w, h, z + 0.1)], 0.042)
    chain(k, [(-0.42, -0.3, 0.95), (-0.72, -0.55, 0.42), (-0.86, -0.8, 0.05)], 0.05)
    chain(k, [(0.42, -0.3, 0.95), (0.74, -0.5, 0.45), (0.92, -0.72, 0.05)], 0.05)
    for x in (-0.88, 0.94):
        k.put(turned([(0.09, 0), (0.08, 0.06), (0.03, 0.1), (0.03, 0.2), (0.05, 0.22), (0, 0.25)], 8), 'demir', (x, -0.78, 0), (0.2, 0, 0))
    skull(k, (-0.38, -0.62, 0.3), 0.15, (0, 0.1, 0.3))
    skull(k, (0.42, -0.6, 0.29), 0.14, (0, -0.15, -0.4))
    for x, y, h in ((-0.66, -0.6, 0.2), (0.02, -0.68, 0.14), (0.66, -0.58, 0.24)):
        candle(k, (x, y, 0.16), 0.048, h, (0.2, 1.0, 0.6))
    for i in range(6):
        k.put(rock(k.r.uniform(0.07, 0.15), i + 80, 0.7), 'kara', (k.j(1.0), 0.75 + k.j(0.2), 0.04), (0, 0, i))


def modlar(k):
    """Where items are broken or made."""
    k.put(turned([(0.5, 0), (0.44, 0.08), (0.42, 0.44), (0.4, 0.48), (0, 0.48)], 30, lambda a, i: 1 + 0.05 * sin(a * 3 + 1) + 0.035 * sin(a * 8)), 'eski')
    for z in (0.12, 0.37):
        k.put(ring(0.44, 0.03, 40, 6), 'demir', (0, 0, z))
    z = 0.48
    k.put(mesh(cube(0.72, 0.44, 0.13)), 'demir', (0, 0, z + 0.065), bevel=0.035)
    k.put(turned([(0.26, 0), (0.17, 0.08), (0.15, 0.16), (0.23, 0.25)], 4), 'demir', (0, 0, z + 0.12), (0, 0, pi / 4), smooth=False, bevel=0.02)
    k.put(block(0.98, 0.38, 0.19, 0.006, 3, 0.08, 0.02, 5), 'demir', (0.08, 0, z + 0.45))
    k.put(turned([(0.15, 0), (0.135, 0.15), (0.08, 0.34), (0.022, 0.5)], 20), 'demir', (-0.36, 0, z + 0.46), (0, -pi / 2 - 0.12, 0))
    top = z + 0.55
    # The blade on it is still soft.
    c = child(k, (-0.32, -0.12, top + 0.02), (0, pi / 2, 0.38))
    b = blade(0.98, 0.062, 0.02)
    c.put(b, glow('modlar', (1.0, 0.16, 0.015), 4.0, 'kor', 'ember'), (0, 0, 0), (0, 0, pi / 2), smooth=False)
    c.put(mesh(cube(0.03, 0.035, 0.2)), 'demir', (0, 0, -0.1), bevel=0.006)
    # Hammer, leaning on the anvil.
    h = child(k, (0.62, -0.26, 0.52), (0.25, 0.5, 0.2))
    h.put(tube([(0, 0, -0.5), (0, 0, 0), (0, 0, 0.42)], 0.03, 8), 'eski')
    h.put(mesh(cube(0.36, 0.17, 0.17)), 'celik', (0, 0, 0.4), bevel=0.025)
    for x in (-0.05, 0.05):
        h.put(mesh(cube(0.026, 0.182, 0.182)), 'tunc', (x, 0, 0.4), bevel=0.006)
    # A bowl of embers.
    c = child(k, (-0.72, -0.12, 0), (0, 0, 0.2))
    c.put(turned([(0.1, 0.24), (0.24, 0.3), (0.29, 0.42), (0.265, 0.42), (0.2, 0.33), (0, 0.32)], 24), 'demir')
    for i in range(3):
        a = i * tau / 3
        c.put(tube(bend([(cos(a) * 0.2, sin(a) * 0.2, 0.32), (cos(a) * 0.24, sin(a) * 0.24, 0.14), (cos(a) * 0.32, sin(a) * 0.32, 0.0)]), 0.024, 6), 'demir')
    for i in range(22):
        a, d = k.r.uniform(0, tau), k.r.random() ** 0.5 * 0.2
        c.put(kept(('komur', i % 5), lambda: rock(0.062, i, 0.8, 2)), glow('modlar', (1.0, 0.16, 0.015), 4.0, 'kor', 'ember') if i % 3 else 'kara', (cos(a) * d, sin(a) * d, 0.4 + k.j(0.025)), (k.j(3), k.j(3), 0))
    for i in range(4):
        flame(c, (k.j(0.12), k.j(0.1), 0.42), k.r.uniform(0.06, 0.1), (1.0, 0.3, 0.05), 5)
    # Orbs for the next try.
    for x, y, m in ((0.34, -0.5, 'altin'), (0.5, -0.56, 'gumus'), (0.24, -0.62, 'tunc')):
        k.put(ball(0.07, 3), m, (x, y, 0.07))
        k.put(ring(0.072, 0.014, 24, 6), 'demir', (x, y, 0.07), (0.5, 0.4, 0))


def filtre(k):
    """What the last fight left, and the light over the one good thing."""
    k.put(mound(0.95, 0.8, 0.22, 3), 'toprak')
    heap(k, 230, 0.82, 0.7, 0.24, (0, 0, 0.03), 0.068)
    k.put(turned([(0.042, 0), (0.04, 1.8), (0.028, 3.7)], 16), glow('filtre', (1.0, 0.045, 0.06), 6.0, 'isik', 'beam'), (0.02, 0, 0.2))
    k.put(turned([(0.15, 0), (0.12, 1.4), (0.07, 3.1)], 20), glow('filtre', (1.0, 0.04, 0.05), 0.8, 'hale', 'beam'), (0.02, 0, 0.2))
    # Sword in the ground, helmet, shield, ribs.
    c = child(k, (-0.36, 0.05, 1.06), (pi + 0.12, 0.3, 0.35))
    sword(c, (0, 0, 0), (0, 0, 0), 1.0)
    d = child(k, (0.5, -0.12, 0.33), (-0.85, 0.35, 0.25))
    pts = [(-0.3, 0.32), (0, 0.4), (0.3, 0.32), (0.28, -0.05), (0, -0.45), (-0.28, -0.05)]
    d.put(mesh(prism([(x * 1.0, z) for x, z in pts], 0.05)), 'demir', (0, 0, 0), (pi / 2, 0, 0), bevel=0.02) if False else d.put(mesh(prism(pts, 0.05)), 'demir', bevel=0.02)
    d.put(mesh(swept(pts, [(-0.025, -0.045), (0.025, -0.045), (0.025, 0.045), (-0.025, 0.045)], True)), 'tunc', bevel=0.006)
    skull(d, (0, -0.06, 0.03), 0.14, (0, 0, 0), 'tunc')
    helmet(k, (-0.12, -0.52, 0.2), 0.9, (0.1, 0.2, 0.35))
    skull(k, (-0.66, -0.4, 0.17), 0.17, (-0.1, 0.35, 0.5))
    for i in range(5):
        x = 0.25 + i * 0.085
        k.put(tube(bend([(x, 0.36, 0.12), (x + 0.02, 0.44, 0.34), (x + 0.03, 0.3, 0.52), (x + 0.03, 0.08, 0.54 - i * 0.03)]), 0.02, 6, lambda t: 1.1 - 0.7 * t), 'kemik')
    bone(k, (-0.85, -0.05, 0.07), (-0.62, 0.42, 0.12), 0.032)
    bone(k, (0.3, -0.72, 0.05), (0.72, -0.56, 0.06), 0.028)
    k.put(ring(0.1, 0.022, 28, 8), 'altin', (0.18, -0.42, 0.32), (0.9, 0.3, 0))
    k.put(gem(6), glow('filtre', (1.0, 0.045, 0.06), 3.0, 'isik2', 'gem'), (0.18, -0.5, 0.36), (0.7, 0, 0), 0.05, smooth=False)


def helmet(k, at, s, rot):
    c = child(k, at, rot, s)
    c.put(turned([(0.2, 0), (0.21, 0.02), (0.205, 0.2), (0.18, 0.32), (0.1, 0.42), (0, 0.46)], 28), 'celik')
    c.put(turned([(0.216, 0.17), (0.224, 0.18), (0.224, 0.215), (0.21, 0.225)], 28), 'tunc')
    c.put(mesh(cube(0.2, 0.06, 0.035)), 'kara', (0, -0.2, 0.15), smooth=False)
    c.put(mesh(cube(0.035, 0.05, 0.36)), 'tunc', (0, -0.205, 0.18), (-0.1, 0, 0), bevel=0.008)
    for z in (0.04, 0.08):
        for x in (-0.08, -0.05, 0.05, 0.08):
            c.put(kept('delik', lambda: ball(0.011, 1)), 'kara', (x, -0.198, z))
    for s_ in (-1, 1):
        c.put(tube(bend([(s_ * 0.19, 0, 0.26), (s_ * 0.33, 0, 0.32), (s_ * 0.4, -0.03, 0.46), (s_ * 0.36, -0.06, 0.62)]), 0.045, 8, lambda t: 1.1 - t), 'kemik')


def rehber(k):
    """The last signpost before the wilds."""
    k.put(block(2.25, 0.15, 0.15, 0.018, 4, 0.08, 0.02), 'eski', (0, 0, 1.12), (0, pi / 2 - 0.05, 0))
    for i in range(13):
        a, d = i * 2.4, 0.16 + 0.03 * i
        k.put(rock(k.r.uniform(0.12, 0.2), i + 3, 0.75), 'tas' if i % 3 else 'kara', (cos(a) * d, sin(a) * d * 0.8, 0.24 - i * 0.015), (k.j(1), k.j(1), a))
    for i, (z, turn, l, s) in enumerate(((1.92, -0.22, 1.12, 1), (1.5, 0.28, 1.0, -1), (1.1, -0.4, 0.86, 1))):
        c = child(k, (0, -0.1, z), (0, 0.06 * s * (1 if i else -1.6), turn))
        w = 0.15
        pts = [(-0.32, w), (l - 0.5, w * 0.92), (l - 0.47, w * 1.35), (l - 0.2, 0), (l - 0.47, -w * 1.35), (l - 0.5, -w * 0.96), (-0.3, -w), (-0.36, -w * 0.3), (-0.29, w * 0.2)]
        pts = [(x * s, z_) for x, z_ in pts]
        bm = prism(pts, 0.055)
        bmesh.ops.triangulate(bm, faces=bm.faces)
        refine(bm, 0.1); ruffle(bm, 0.008, 4, i)
        c.put(mesh(bm), 'eski')
        for x in (-0.05, 0.06):
            c.put(kept('civi', lambda: ball(0.032, 2)), 'demir', (x, -0.035, 0.05 * (1 if x > 0 else -1)))
        for j in range(3 + (i == 0)):
            rune(c, i * 2 + j, (s * (0.14 + j * 0.13), -0.033, 0), (0, 0, 0), 0.052, 'murekkep', 0.17)
    # An arm of iron with the lantern.
    k.put(tube(bend([(0.03, 0, 2.12), (-0.16, -0.05, 2.3), (-0.42, -0.1, 2.3), (-0.52, -0.12, 2.14)]), 0.024, 8), 'demir')
    chain(k, [(-0.52, -0.12, 2.14), (-0.52, -0.12, 2.06), (-0.52, -0.12, 1.98)], 0.026)
    lantern(k, (-0.52, -0.12, 1.55), 1.0, (1.0, 0.45, 0.12))
    skull(k, (-0.02, -0.03, 2.36), 0.17, (0.1, -0.08, 0.15))
    skull(k, (0.42, -0.42, 0.13), 0.15, (0, 0.2, -0.4))
    chain(k, [(0.12, -0.08, 0.95), (0.2, -0.2, 0.7), (0.05, -0.16, 0.55)], 0.03)
    k.put(cloth(0.34, 0.02, 0.62, 8, 26, 0.9), 'kumas', (0.12, 0.02, 0.98))
    bone(k, (-0.55, -0.3, 0.05), (-0.2, -0.52, 0.05), 0.03)


def notlar(k):
    """A reading desk from a chapel that is gone."""
    k.put(turned([(0.52, 0), (0.5, 0.1), (0.38, 0.13), (0.36, 0.2), (0.2, 0.25), (0.13, 0.36), (0.11, 0.62), (0.17, 0.7), (0.24, 0.84), (0, 0.84)], 8), 'kara', (0, 0.05, 0), (0, 0, pi / 8), smooth=False, bevel=0.014)
    for i in range(4):
        a = i * pi / 2 + pi / 4
        k.put(tube(bend([(cos(a) * 0.12, 0.05 + sin(a) * 0.12, 0.66), (cos(a) * 0.3, 0.05 + sin(a) * 0.3, 0.5), (cos(a) * 0.32, 0.05 + sin(a) * 0.32, 0.3), (cos(a) * 0.46, 0.05 + sin(a) * 0.46, 0.12)]), 0.035, 6), 'demir')
    c = child(k, (0, 0, 1.0), (0.42, 0, 0))
    c.put(block(1.5, 1.0, 0.09, 0.008, 5, 0.1, 0.02), 'ahsap', (0, 0, 0))
    c.put(mesh(cube(1.52, 0.07, 0.13)), 'tunc', (0, -0.5, 0.045), bevel=0.014)
    for x in (-0.76, 0.76):
        c.put(mesh(cube(0.05, 1.04, 0.12)), 'demir', (x, 0, 0), bevel=0.012)
    # The book.
    c.put(mesh(cube(1.12, 0.74, 0.03)), 'deri', (0, 0, 0.062), bevel=0.01)
    for s in (-1, 1):
        bm = bmesh.new()
        g = {}
        for i in range(15):
            t = i / 14
            h = 0.03 + 0.105 * min(1, t * 6) * (1 - t ** 2.4 * 0.72)
            for j in range(9):
                g[i, j] = bm.verts.new((s * t * 0.51, (j / 8 - 0.5) * 0.66, 0.065 + h + 0.004 * noise.noise(V((t * 6, j * 0.9, s)))))
                g[i, j, 'u'] = bm.verts.new((s * t * 0.53, (j / 8 - 0.5) * 0.66, 0.075))
        for i in range(14):
            for j in range(8):
                bm.faces.new((g[i, j], g[i + 1, j], g[i + 1, j + 1], g[i, j + 1]))
            for j in (0, 8):
                bm.faces.new((g[i, j], g[i + 1, j], g[i + 1, j, 'u'], g[i, j, 'u']))
        for j in range(8):
            bm.faces.new((g[14, j], g[14, j + 1], g[14, j + 1, 'u'], g[14, j, 'u']))
        c.put(mesh(bm), 'kagit')
        for j in range(8):
            c.put(mesh(cube(0.34 * k.r.uniform(0.7, 1), 0.012, 0.004)), 'murekkep', (s * 0.255, 0.23 - j * 0.062, 0.203 - 0.008), (0, s * 0.07, 0))
    c.put(kept('serit', lambda: mesh(cube(0.045, 0.9, 0.006))), 'kumas', (0.02, -0.1, 0.17))
    # Ink, a raven's feather and wax over everything.
    c.put(turned([(0.075, 0), (0.09, 0.03), (0.08, 0.1), (0.045, 0.12), (0.05, 0.15), (0.035, 0.15), (0, 0.1)], 18), 'kara', (-0.65, 0.3, 0.04))
    c.put(feather(), 'murekkep', (-0.65, 0.3, 0.16), (-0.35, -0.35, 0.3))
    for x, y, h in ((0.64, 0.38, 0.26), (0.7, 0.24, 0.15), (0.58, 0.27, 0.1)):
        q = child(c, (x, y, 0.04), (-0.42, 0, 0))
        candle(q, (0, 0, 0), 0.052, h)
    skull(k, (0.55, -0.36, 0.15), 0.17, (0, -0.1, -0.3))
    candle(k, (0.42, -0.52, 0.0), 0.045, 0.12)
    book(k, (-0.52, -0.42, 0.0), 0.34, 0.5)
    book(k, (-0.5, -0.4, 0.096), 0.3, 0.15, 'kumas')


def feather():
    bm = bmesh.new()
    g, n = {}, 18
    for i in range(n + 1):
        t = i / n
        w = 0.075 * math.sin(pi * min(1, t * 0.9 + 0.02)) ** 0.7 * (0 if t < 0.2 else 1) * (1 - 0.2 * (i % 5 == 0)) + 0.006
        for j, s in enumerate((-1, 0, 1)):
            g[i, j] = bm.verts.new((s * w + 0.12 * t * t, 0.02 * abs(s) * t, t * 0.62))
    for i in range(n):
        for j in range(2):
            bm.faces.new((g[i, j], g[i, j + 1], g[i + 1, j + 1], g[i + 1, j]))
    return mesh(bm)


# ---------------------------------------------------------------- zemin

SQ = 1.18

def ragged(a):
    return 7.55 + 0.75 * noise.noise(V((cos(a) * 2.1, sin(a) * 2.1, 3))) + 0.35 * noise.noise(V((cos(a) * 7, sin(a) * 7, 1)))


def ground(k):
    """The round floor of a sunken hall, broken off all around."""
    rings = [1.35, 2.6, 3.9, 5.2, 6.4, 7.5, 8.4]
    count = [9, 14, 20, 26, 32, 34]
    flat = Matrix.Rotation(pi / 2, 3, 'X')
    squash = Matrix.Diagonal((1, 1 / SQ, 1))

    def slab(pts, z, h, seed, mat='kaldirim', tilt=0.0, rough=0.02):
        bm = prism(pts, h)
        bmesh.ops.rotate(bm, cent=(0, 0, 0), matrix=flat, verts=bm.verts)
        mid = sum((v.co for v in bm.verts), V()) / len(bm.verts)
        for v in bm.verts:
            v.co -= mid
        bmesh.ops.bevel(bm, geom=bm.edges[:], offset=0.035, segments=2, affect='EDGES')
        refine(bm, 0.17); ruffle(bm, rough, 2.4, seed, 0.6)
        for v in bm.verts:
            v.co = squash @ v.co
        k.put(mesh(bm), mat, (mid.x, mid.y / SQ, z - h / 2), (k.j(tilt), k.j(tilt), 0))

    n = 0
    for i, c in enumerate(count):
        a, b = rings[i], rings[i + 1]
        for s in range(c):
            t0, t1 = (s + 0.5 * (i % 2)) / c * tau, (s + 1 + 0.5 * (i % 2)) / c * tau
            mid = (t0 + t1) / 2
            edge = ragged(-mid)
            if a > edge - 0.25:
                continue
            n += 1
            gone = k.r.random()
            if i > 1 and gone < 0.05:
                continue
            g = 0.028
            out = min(b, edge) - g
            fan = [t0 + g / a + (t1 - t0 - 2 * g / a) * q / 4 for q in range(5)]
            pts = [((out + (0.12 * noise.noise(V((t * 9, i, 1))) if out < b - g - 0.01 else 0)) * sin(t), out * cos(t)) for t in fan] + [((a + g) * sin(t), (a + g) * cos(t)) for t in fan[::-1]]
            drop = 0.05 * k.r.random() ** 2 + (0.12 * k.r.random() if i > 3 else 0)
            slab(pts, -drop, 0.34, n, 'kaldirim', 0.012 + (0.03 if i > 3 else 0))
    # The seal in the middle.
    disc = [(1.33 * sin(tau * t / 40), 1.33 * cos(tau * t / 40)) for t in range(40)]
    slab(disc, -0.01, 0.3, 500, 'kara', 0, 0.012)
    s = child(k, (0, 0, 0), (0, 0, 0))
    s.w = s.w @ Matrix.Diagonal((1, 1 / SQ, 1, 1))
    for R in (1.2, 0.86):
        s.put(ring(R, 0.022, 72, 6), 'tunc', (0, 0, -0.005))
    for i in range(12):
        a = tau * i / 12
        rune(child(s, (sin(a) * 1.03, -cos(a) * 1.03, 0.0), (0, 0, a)), i, (0, 0, 0), (-pi / 2, 0, 0), 0.1, 'tunc', 0.13)
    # Engraved bands between the rings.
    for R in (2.6, 5.2):
        s.put(ring(R, 0.02, 160, 6), 'demir', (0, 0, -0.03))
    # Earth under the stones and the torn rock below.
    bm = bmesh.new()
    N, rows = 200, []
    for z, f, r in ((-0.13, 0.985, 0.0), (-0.4, 1.0, 0.05), (-0.75, 0.985, 0.14), (-1.2, 0.93, 0.24), (-1.75, 0.84, 0.34), (-2.4, 0.66, 0.45), (-3.1, 0.42, 0.5), (-3.8, 0.12, 0.3)):
        row = []
        for j in range(N):
            a = tau * j / N
            q = ragged(a) * f * (1 + 0.0) + r * 1.3 * noise.noise(V((cos(a) * 5, sin(a) * 5, z * 0.9))) + r * 0.6 * noise.noise(V((cos(a) * 17, sin(a) * 17, z * 2.4)))
            row.append(bm.verts.new((q * cos(a), q * sin(a) / SQ, z + r * 0.35 * noise.noise(V((cos(a) * 8, sin(a) * 8, z))))))
        rows.append(row)
    for p, q in zip(rows, rows[1:]):
        for j in range(N):
            bm.faces.new((p[j], p[(j + 1) % N], q[(j + 1) % N], q[j]))
    bm.faces.new(rows[0])
    k.put(mesh(bm), 'toprak', smooth=False)
    ruins(k)


def ruins(k):
    # Pillars of the hall: only a few still stand.
    for x, y, h, s in ((-1.98, 5.35, 2.2, 1), (1.98, 5.35, 2.9, 2), (-5.05, 3.75, 1.5, 3), (5.1, 3.7, 0.9, 4), (-6.95, 1.5, 0.6, 5), (6.95, 1.55, 1.25, 6)):
        c = child(k, (x, y, -0.05), (k.j(0.02), k.j(0.02), k.j(0.4)))
        c.put(block(0.86, 0.86, 0.2, 0.02, s, 0.1), 'tas', (0, 0, 0.1))
        z = 0.2
        while z < h:
            d = min(0.62, h - z + 0.06)
            me = turned([(0.29, 0), (0.31, 0.02), (0.31, d - 0.03), (0.29, d - 0.01), (0, d - 0.01)] if z + 0.62 < h else [(0.29, 0), (0.31, 0.02), (0.31, d * 0.6), (0.24, d * 0.85), (0.1, d), (0, d * 0.95)], 40, lambda a, i: 1 - 0.07 * abs(sin(a * 5)) ** 3 * (0 < i < 4))
            bm = bmesh.new(); bm.from_mesh(me); refine(bm, 0.12); ruffle(bm, 0.022, 3, s * 10 + z)
            c.put(mesh(bm), 'tas', (k.j(0.02), k.j(0.02), z), (0, 0, k.j(3)))
            z += d
        if h > 2:
            # What is left of a banner.
            b = child(c, (0, 0, h - 0.18), (0, 0, 0))
            b.put(ring(0.335, 0.03, 36, 6), 'demir', (0, 0, 0.02))
            b.put(tube([(-0.34, -0.36, 0), (0, -0.36, 0), (0.34, -0.36, 0)], 0.024, 8), 'demir')
            b.put(cloth(0.56, 0.02, 1.35, s + 3, 40, 0.85), 'kumas', (0, -0.34, 0))
            b.put(ring(0.12, 0.014, 32, 6), 'tunc', (0, -0.42, -0.42), (pi / 2, 0, 0))
            rune(b, s + 2, (0, -0.42, -0.42), (0, 0, 0), 0.075, 'tunc', 0.14)
        for i in range(5):
            a = k.r.uniform(0, tau)
            k.put(rock(k.r.uniform(0.08, 0.2), s * 9 + i, 0.75), 'tas', (x + cos(a) * 0.62, y + sin(a) * 0.5, 0.03), (0, 0, a))
    # A drum that fell.
    k.put(turned([(0.29, -0.35), (0.31, -0.32), (0.31, 0.32), (0.29, 0.35), (0, 0.35)], 40, lambda a, i: 1 - 0.07 * abs(sin(a * 5)) ** 3), 'tas', (5.0, -4.15, 0.26), (pi / 2, 0, 0.7))
    # Rubble, bones and candles where nobody walks.
    for i in range(90):
        a = k.r.uniform(0, tau)
        d = ragged(a) * k.r.uniform(0.83, 0.985)
        k.put(kept(('moloz', i % 14), lambda: rock(1, i + 200, 0.7)), 'kara' if i % 3 else 'tas', (cos(a) * d, sin(a) * d / SQ, k.r.uniform(-0.05, 0.05)), (k.j(1), k.j(1), a * 3), 0.05 + 0.2 * k.r.random() ** 3)
    for x, y, r in ((-4.4, -4.6, 0.4), (3.0, -5.2, -0.3), (-1.7, -5.3, 0.1), (6.6, -0.9, -0.8)):
        skull(k, (x, y, 0.13), 0.17, (0, k.j(0.4), r))
        bone(k, (x + 0.25, y - 0.12, 0.04), (x + 0.62, y + 0.1, 0.04), 0.03)
    for x, y, m in ((-1.72, -4.95, 4), (1.75, -4.9, 5), (4.85, -2.75, 3), (-4.95, -3.75, 3), (-1.62, 4.75, 3), (1.6, 4.72, 3)):
        for i in range(m):
            a = i * 2.2
            candle(k, (x + cos(a) * 0.13 * (i > 0), y + sin(a) * 0.11 * (i > 0), 0), 0.05, 0.3 - 0.055 * i + k.j(0.02), (1.0, 0.42, 0.1))

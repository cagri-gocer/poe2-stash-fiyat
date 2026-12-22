"""Hideout'u Blender'da kurar ve programın kullandığı ışık katmanlarını çıkarır.

blender -b --factory-startup --python sanat/hideout.py -- <iş> [klasör] [örnek] [büyüklük]
  iş: hepsi | sahne | baslar | dosya | yakin:<nesne>
"""
import sys, os, json, time
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import numpy as np
from parca import *
import parca, nesne

ARGS = sys.argv[sys.argv.index('--') + 1:] if '--' in sys.argv else ['sahne']
JOB = ARGS[0]
OUT = os.path.abspath(ARGS[1]) if len(ARGS) > 1 else os.path.join(HERE, '..', 'data', 'sahne')
RAYS = int(ARGS[2]) if len(ARGS) > 2 else 256
SCALE = float(ARGS[3]) if len(ARGS) > 3 else 1.0
os.makedirs(OUT, exist_ok=True)

WARM = (1.0, 0.56, 0.22)
# name, place, turn, middle, size, lamp, colour, watts, how much of the picture shows on its page
THINGS = [
    ('stash', (0, -2.5), 0.0, 0.8, 1.45, (0.0, -0.45, 1.75), WARM, 190),
    ('harita', (0, 3.0), 0.0, 1.55, 2.45, (0.0, -0.55, 1.75), (0.1, 0.55, 1.0), 420),
    ('fiyat', (3.3, -3.25), 0.22, 1.0, 1.4, (0.1, -0.9, 2.35), (1.0, 0.6, 0.26), 120),
    ('ara', (5.5, 0.45), 0.0, 0.9, 1.25, (0.0, -0.95, 1.5), (0.45, 0.18, 1.0), 190),
    ('piyasa', (-3.35, -3.1), 0.1, 0.75, 1.35, (0.15, -0.8, 1.8), (0.5, 1.0, 0.42), 105),
    ('ticaret', (-5.35, 0.25), -0.42, 1.25, 1.7, (0.0, -1.15, 2.25), (1.0, 0.42, 0.13), 190),
    ('kayit', (3.7, 3.7), 0.38, 1.25, 1.65, (0.0, -1.1, 1.6), (0.36, 0.6, 1.0), 170),
    ('regex', (-3.6, 3.55), -0.55, 1.45, 1.75, (0.0, -1.25, 1.6), (0.12, 1.0, 0.6), 160),
    ('modlar', (2.6, 0.2), 0.3, 0.6, 1.1, (-0.1, -0.6, 1.5), (1.0, 0.27, 0.06), 100),
    ('filtre', (-2.1, 0.4), 0.0, 1.5, 2.0, (0.0, -0.6, 1.1), (1.0, 0.09, 0.1), 120),
    ('rehber', (-6.05, -2.75), -0.2, 1.15, 1.5, (-0.5, -0.6, 1.75), (1.0, 0.55, 0.2), 85),
    ('notlar', (6.05, -2.75), 0.32, 0.75, 1.25, (0.45, -0.45, 1.85), (1.0, 0.56, 0.22), 85),
]
NAMES = [t[0] for t in THINGS]
FULL = (1500, 1170)


def setup():
    s = bpy.context.scene
    for o in list(bpy.data.objects):
        bpy.data.objects.remove(o)
    s.render.engine = 'CYCLES'
    p = bpy.context.preferences.addons['cycles'].preferences
    for kind in ('OPTIX', 'CUDA', 'HIP', 'ONEAPI'):
        try:
            p.compute_device_type = kind
            p.get_devices()
            if any(d.type == kind for d in p.devices):
                for d in p.devices:
                    d.use = d.type == kind
                s.cycles.device = 'GPU'
                break
        except TypeError:
            pass
    c = s.cycles
    c.samples, c.use_adaptive_sampling, c.adaptive_threshold = RAYS, True, 0.02
    c.use_denoising = True
    c.max_bounces, c.diffuse_bounces, c.glossy_bounces, c.transparent_max_bounces = 5, 3, 3, 12
    c.sample_clamp_indirect, c.sample_clamp_direct = 3.0, 12.0
    c.caustics_reflective = c.caustics_refractive = False
    s.render.use_persistent_data = True
    s.view_settings.view_transform = 'Raw'
    s.render.film_transparent = True
    s.render.image_settings.file_format = 'OPEN_EXR'
    s.render.image_settings.color_depth = '16'
    w = bpy.data.worlds.new('gece')
    s.world = w
    w.use_nodes = True
    return s


def build(only=None):
    materials()
    k = Kit('zemin', seed=7)
    nesne.ground(k)
    lamps = {}
    for i, (name, (x, y), turn, up, size, lamp, colour, watts) in enumerate(THINGS):
        k = Kit(name, (x, y, 0), turn, i + 1)
        if only and name != only:
            continue
        getattr(nesne, name)(k)
        d = bpy.data.lights.new(name, 'POINT')
        d.color, d.energy, d.shadow_soft_size = colour, watts, 0.22
        o = bpy.data.objects.new(f'{name} lamba', d)
        o.matrix_world = k.w @ Matrix.Translation(V(lamp))
        k.c.objects.link(o)
        lamps[name] = (d, watts)
    moon = bpy.data.lights.new('ay', 'SUN')
    moon.color, moon.angle = (0.52, 0.72, 1.0), 0.06
    o = bpy.data.objects.new('ay', moon)
    o.rotation_euler = V((0.5, 0.35, -0.95)).to_track_quat('-Z', 'Y').to_euler()
    bpy.context.scene.collection.objects.link(o)
    return lamps, moon


def light(lamps, moon, lit, night):
    """Only the named lamps shine; `night` is the strength of moon and sky."""
    for name, (d, watts) in lamps.items():
        d.energy = watts if name in lit else 0.0
    moon.energy = 0.62 * night
    bg = bpy.context.scene.world.node_tree.nodes['Background']
    bg.inputs[0].default_value = (0.42, 0.62, 1.0, 1)
    bg.inputs[1].default_value = 0.035 * night
    for name, all_ in GLOWS.items():
        # The candles on the floor belong to the night.
        on = 1.0 if name in lit or (name == 'zemin' and night) else (0.05 if night else 0.0)
        for node, power in all_:
            node.outputs[0].default_value = power * on
    for m in bpy.data.materials:
        m.node_tree.update_tag()


def camera(at, to, zoom, shift, size):
    """`zoom` and `shift` count in half picture heights."""
    s = bpy.context.scene
    d = bpy.data.cameras.new('goz')
    o = bpy.data.objects.new('goz', d)
    s.collection.objects.link(o)
    w, h = size
    d.sensor_fit, d.sensor_width = 'HORIZONTAL', 36
    d.lens = zoom * 18 * h / w
    d.shift_x, d.shift_y = -shift[0] * h / 2 / w, -shift[1] * h / 2 / w
    o.location = at
    o.rotation_euler = (V(to) - V(at)).to_track_quat('-Z', 'Y').to_euler()
    s.camera = o
    s.render.resolution_x, s.render.resolution_y, s.render.resolution_percentage = w, h, 100
    a = (V(to) - V(at)).normalized()
    r = a.cross(V((0, 0, 1))).normalized()
    u = r.cross(a)

    def see(p):
        q = V(p) - V(at)
        z = q.dot(a)
        x, y = q.dot(r) / z * zoom + shift[0], q.dot(u) / z * zoom + shift[1]
        return (x * h / w + 1) / 2, (1 - y) / 2
    return see


def shoot():
    s = bpy.context.scene
    path = os.path.join(bpy.app.tempdir, 'kare.exr')
    s.render.filepath = path
    bpy.ops.render.render(write_still=True)
    img = bpy.data.images.load(path, check_existing=False)
    w, h = img.size
    a = np.empty(w * h * 4, np.float32)
    img.pixels.foreach_get(a)
    bpy.data.images.remove(img)
    return a.reshape(h, w, 4)[::-1, :, :3].copy()


def blur(a, r):
    x = np.arange(-int(r * 3), int(r * 3) + 1)
    g = np.exp(-x * x / (2 * r * r)); g /= g.sum()
    for ax in (0, 1):
        n = a.shape[ax] + len(g)
        f = np.fft.rfft(a, n, axis=ax) * np.fft.rfft(g, n).reshape([-1 if i == ax else 1 for i in range(3)])
        b = np.fft.irfft(f, n, axis=ax)
        a = np.take(b, range(len(g) // 2, len(g) // 2 + a.shape[ax]), axis=ax)
    return a.astype(np.float32)


def bloom(a, k=1.0):
    """What shines spills a little light into the air around it."""
    hot = np.minimum(np.maximum(a - 0.55, 0), 5)
    unit = a.shape[0] / 1170 * k
    return a + blur(hot, 5 * unit) * 0.16 + blur(hot, 18 * unit) * 0.09 + blur(hot, 60 * unit) * 0.07


def shown(v):
    """As the program shows it."""
    v = v * 1.25
    v = (v * (2.51 * v + 0.03)) / (v * (2.43 * v + 0.59) + 0.14)
    return np.clip(v, 0, 1) ** (1 / 2.2)


def save(path, a, quality):
    h, w, _ = a.shape
    img = bpy.data.images.new('cikti', w, h, alpha=False)
    img.colorspace_settings.name = 'Non-Color'
    px = np.ones((h, w, 4), np.float32)
    px[:, :, :3] = np.clip(a, 0, 1)
    img.pixels.foreach_set(px[::-1].ravel())
    img.filepath_raw = path
    img.file_format = 'PNG' if path.endswith('.png') else 'JPEG'
    img.save(quality=quality) if quality else img.save()
    bpy.data.images.remove(img)
    print('YAZILDI', os.path.basename(path), f'{w}x{h}', os.path.getsize(path) // 1024, 'KB')


def scene(lamps, moon):
    w, h = int(FULL[0] * SCALE), int(FULL[1] * SCALE)
    see = camera((0, -14.2, 10.6), (0, 0, 0.35), 2.62, (0, -0.02), (w, h))
    total, index = None, []
    for i, name in enumerate(['ay'] + NAMES):
        t = time.time()
        light(lamps, moon, [name], 0.0 if i else 1.0)
        a = bloom(np.nan_to_num(shoot()))
        a = np.clip(a, 0, 4)
        if i:
            # The faintest far light cannot be seen but would make every layer as big as the picture.
            k = np.clip((blur(a.max(2, keepdims=True), 12) - 0.004) / 0.014, 0, 1)
            a *= k * k * (3 - 2 * k)
        print('KATMAN', name, f'{time.time() - t:.1f} sn', 'ort', a.mean().round(4))
        total = a * (0.8 if i else 1.0) + (0 if total is None else total)
        if SCALE != 1.0:
            continue
        x0, y0, x1, y1 = 0, 0, w, h
        if i:
            m = a.max(2) > 0.004
            ys, xs = np.where(m.any(1))[0], np.where(m.any(0))[0]
            x0, y0, x1, y1 = int(xs[0]), int(ys[0]), int(xs[-1]) + 1, int(ys[-1]) + 1
        save(f'{OUT}/{name}.jpg', np.sqrt(a[y0:y1, x0:x1] / 4), 86 if i == 0 else 82)
        if i == 0:
            index.append('    ("ay", 0, 0, [0.5000, 0.5000], 1.0000, 0.0000, 0.0000),')
            continue
        _, (x, y), _, up, size, *_ = THINGS[i - 1]
        at, foot, head = see((x, y, up * 0.8)), see((x, y - size * 0.55, 0)), see((x, y, up + size * 0.55))
        index.append(f'    ("{name}", {x0}, {y0}, [{at[0]:.4f}, {at[1]:.4f}], {foot[1]:.4f}, {head[1]:.4f}, {size / 14 * 0.62:.4f}),')
    save(f'{OUT}/onizleme.png', shown(total), 0)
    if SCALE == 1.0:
        with open(f'{OUT}/yerler.rs', 'w', encoding='utf8', newline='\n') as f:
            f.write('// `sanat/hideout.py` yazar: ad, katmanın sol üstü, nesnenin ortası, ayağı, tepesi, yarıçapı.\n&[\n' + '\n'.join(index) + '\n]\n')


def close(lamps, moon, name):
    """The thing right, darkness left: the head of its page."""
    _, (x, y), _, up, size, *_ = THINGS[NAMES.index(name)]
    w, h = 1160, 260
    mid = V((x, y, up * 0.86))
    camera(mid + V((-0.30, -0.85, 0.44)).normalized() * (6.5 * size / 1.02), mid, 5.7, (3.05, -0.04), (w, h))
    for n in NAMES:
        bpy.data.collections[n].hide_render = n != name
    light(lamps, moon, [name], 1.0)
    a = bloom(np.nan_to_num(shoot()), 3.0)
    for n in NAMES:
        bpy.data.collections[n].hide_render = False
    return a


def heads(lamps, moon):
    u = np.arange(1160) / 1160
    m = np.clip((u - 0.42) / 0.34, 0, 1)
    m = (m * m * (3 - 2 * m)).reshape(1, -1, 1)
    for name in NAMES:
        save(f'{OUT}/bas-{name}.jpg', shown(close(lamps, moon, name) * 2.1 * m), 88)


T = time.time()
setup()
lamps, moon = build(None if not JOB.startswith('yakin') else None)
print('KURULDU', f'{time.time() - T:.1f} sn', len(bpy.data.objects), 'parça', sum(len(m.polygons) for m in bpy.data.meshes), 'yüzey')
if JOB == 'dosya':
    light(lamps, moon, NAMES, 1.0)
    camera((0, -14.2, 10.6), (0, 0, 0.35), 2.62, (0, -0.02), FULL)
    bpy.context.scene.render.filepath = '//'
    path = os.path.join(OUT, 'hideout.blend')
    bpy.ops.wm.save_as_mainfile(filepath=path, compress=False)
    # Blender notes the folders of whoever saves; they are nobody's business.
    import re, zstandard
    with open(path, 'rb') as f:
        raw = f.read()
    raw = re.sub(rb'[A-Za-z]:\\Users\\[^\x00]*', lambda m: b'\x00' * len(m[0]), raw)
    with open(path, 'wb') as f:
        f.write(zstandard.ZstdCompressor(level=12).compress(raw))
if JOB in ('sahne', 'hepsi'):
    scene(lamps, moon)
if JOB in ('baslar', 'hepsi'):
    heads(lamps, moon)
if JOB.startswith('yakin:'):
    # A big look at some things, to judge the models.
    for name in (NAMES if JOB == 'yakin:hepsi' else JOB[6:].split(',')):
        _, (x, y), _, up, size, *_ = THINGS[NAMES.index(name)]
        mid = V((x, y, up * 0.86))
        px = int(620 * SCALE)
        camera(mid + V((-0.30, -0.85, 0.44)).normalized() * (6.5 * size / 1.02), mid, 5.6, (0, 0), (px, px))
        for n in NAMES:
            bpy.data.collections[n].hide_render = n != name
        light(lamps, moon, [name], 1.0)
        save(f'{OUT}/yakin-{name}.png', shown(bloom(np.nan_to_num(shoot()), 1.8) * 1.2), 0)
print('BITTI', f'{time.time() - T:.1f} sn')

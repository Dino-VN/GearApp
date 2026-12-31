"""Original mouse lofts. Rebuild with Python 3.11+, numpy, blake3 and PyNaCl:
    python scripts/mice/build.py --keys /path/to/.env v3
    python scripts/gen-models.py

The profiles are hand-set from the product pictures. Work in mm from the
nose towards the palm, X positive on the thumb side, Y up from the desk.
No scans, source meshes or intermediate models are needed.
"""

from argparse import ArgumentParser
from dataclasses import dataclass
from pathlib import Path

import numpy as np

from gm3d import publish, publisher

SHELL, BASE = 9, 10


def xyz(x, y, t):
    return np.stack(np.broadcast_arrays(x, y, -t), axis=-1)


def smooth(t):
    k = np.clip(t, 0, 1)
    return k*k*(3 - 2*k)


def curve(t, knots, values):
    """Cubic Hermite interpolation, flat at an extremum."""
    x, y = np.array(knots), np.array(values)
    d = np.diff(y)/np.diff(x)
    slopes = np.r_[d[0], np.where(d[:-1]*d[1:] > 0, (d[:-1]+d[1:])/2, 0), d[-1]]
    i = np.clip(np.searchsorted(x, t) - 1, 0, len(x)-2)
    h = x[i+1]-x[i]
    a = np.clip((t-x[i])/h, 0, 1)
    return y[i] + (y[i+1]-y[i])*smooth(a) + h*a*(1-a)*((1-a)*slopes[i]-a*slopes[i+1])


def line(n):
    return np.linspace(0, 1, n)


class Mesh:
    def __init__(self):
        self.grids = []
        self.count = 0

    def grid(self, part, p, outward, dark=1):
        """One part per patch. Keep split normals at hard corners."""
        h, w, _ = p.shape
        dv, du = np.gradient(p, axis=(0, 1))
        normal = np.cross(du, dv)
        ids = np.arange(h*w).reshape(h, w) + self.count
        a, b = ids[:-1, :-1], ids[:-1, 1:]
        faces = np.stack((a, b, a+w, b, b+w, a+w), axis=-1).reshape(-1, 3)
        if np.sum(normal * outward) < 0:
            normal = -normal
            faces = faces[:, ::-1]
        shade = np.broadcast_to(np.rint(dark).clip(0, 15), (h, w)).astype('u1')
        self.grids.append((p.reshape(-1, 3), normal.reshape(-1, 3),
                           (shade*16 + part).ravel(), faces))
        self.count += h*w

    def finish(self, dimensions):
        p, n, labels, faces = (np.concatenate(block) for block in zip(*self.grids))
        scale = np.array(dimensions)/np.ptp(p, axis=0)
        return p*scale, n/scale, labels, faces


def pad(mesh, part, center, u, v, normal, radius, height, power=3.8):
    """A bevelled superellipse. Use a dark skirt at the joint."""
    angle = line(81)[None, :]*2*np.pi
    a, b = np.cos(angle), np.sin(angle)
    k = (abs(a)**power+abs(b)**power)**(-1/power)
    axis = (a[..., None]*u + b[..., None]*v)*k[..., None]
    r = np.array([1.09, 1.09, 1.05, .99, .99, .98, .95, .90, .80, .55, .25, .002])
    y = np.array([-1, .02, .12, .12, .60, .75, .85, .92, .97, 1, 1.02, 1.03])
    p = center + axis*r[:, None, None]*radius + np.array(normal)*y[:, None, None]*height
    mesh.grid(part, p, normal, np.array([13, 12, 12, 10, 6, 4, 2, 1, 1, 1, 1, 1])[:, None])


@dataclass
class Mouse:
    length: float
    width: float
    height: float
    widths: tuple  # half widths at the stations below
    crown: tuple   # centerline height at the same stations
    nose: float    # sweep of leading edge at the shoulder
    split: float   # main button length
    bow: float     # sweep of rear seam
    wheel: float   # distance from nose to wheel center
    thumb: tuple   # forward edge, gap center, rear edge and height of gap
    dpi: float = 0  # distance from nose, zero for an underside switch

    stations = (0, .12, .25, .4, .52, .64, .74, .82, .9, .96, .99, 1)

    def width_at(self, t):
        return curve(t/self.length, self.stations, self.widths)

    def high(self, t):
        return curve(t/self.length, self.stations, self.crown)

    def seam(self, u):
        return self.split - self.bow*u**2 - 2.4*u**16

    def front(self, u):
        if not self.dpi:
            return self.nose*(.52*u**2 + .48*u**6)
        return self.nose*(.73*np.maximum(abs(u)-.16, 0)/.84 + .27*u**4)

    def top(self, u, t):
        w = self.width_at(t)
        h = self.high(t)
        palm = smooth((t/self.length-.33)/.37)
        drop = (4.7+6.2*palm)*np.minimum(1, w/24)
        dish = 1.3*(1-palm)*np.sin(np.pi*u)**2
        y = h - drop*(.33*u**2 + .67*u**6) - dish
        return xyz(w*u*.96, y, t)

    def buttons(self, mesh):
        # A raised bridge ahead of the wheel, and two dished paddles
        # that meet behind the wheel. The shell below closes the gaps.
        along = line(70)[:, None]
        across = line(40)[None, :]
        for sign in [-1, 1]:
            u = sign*across
            t = self.front(u)*(1-along) + (self.seam(u)+1)*along
            p = self.top(u, t)
            p[..., 1] -= 1.25*(1-u**12)
            mesh.grid(SHELL, p, [0, 1, 0], 13)
            t = along*self.split
            rail = 4.24*(1-smooth((t-self.wheel-8.7)/1.35))
            u = sign*(across*.972 + (1-across)*(rail+.33)/(.96*self.width_at(t)))
            t = self.front(u)*(1-along) + (self.seam(u)-.24)*along
            p = self.top(u, t)
            # Rolled edges on each side of a shadow gap.
            dist = np.minimum(np.minimum(along, 1-along)*self.split,
                              np.minimum(across, 1-across)*22)
            p[..., 1] -= .28*np.exp(-dist*4)
            mesh.grid(int(sign < 0), p, [0, 1, 0], 1+5*np.exp(-dist*3))
            for edge, out in [(p[:, 0], [-sign, 0, 0]), (p[:, -1], [sign, 0, 0]),
                              (p[0], [0, 0, 1]), (p[-1], [0, 0, -1])]:
                wall = edge[None] - line(4)[:, None, None]*[0, 1.65, 0]
                mesh.grid(int(sign < 0), wall, out, np.array([6, 9, 11, 13])[:, None])
        u = 2*across-1
        t = self.front(u*.156) + (self.wheel-9.3-self.front(u*.156))*line(16)[:, None]
        mesh.grid(SHELL, self.top(u*4.27/(.96*self.width_at(t)), t), [0, 1, 0], 2+4*u**10)
        if self.dpi:
            slope = (self.high(self.dpi+1)-self.high(self.dpi-1))*.5
            pad(mesh, 5, xyz(0, self.high(self.dpi), self.dpi), [3.6, 0, 0],
                [0, 4.45*slope, -4.45], [0, 1, slope], 1, 1.35)

    def body(self, mesh):
        u = np.linspace(-1, 1, 91)[None, :]
        along = np.sin(line(80)[:, None]*(np.pi/2))
        t = self.seam(u)+.24 + (self.length-self.seam(u)-.24)*along
        p = self.top(u, t)
        mesh.grid(SHELL, p, [0, 1, 0], 1+3*np.exp(-along*110))
        mesh.grid(SHELL, p[0][None]-line(4)[:, None, None]*[0, 1.6, 0], [0, 0, 1], 9)
        # Shoulders and front wall share their perimeter, including
        # the rounded transition to the lower rim and the sole.
        t = self.nose + (self.length-self.nose)*np.sin(line(121)[:, None]*np.pi/2)
        f = line(30)[:, None]
        w = self.width_at(t)
        flare = .96 + .06*(1-(1-f)**11) - .07*f - .067*f**7
        front = self.front(u)
        edge = self.top(u, front)
        y = (edge[..., 1]-1.25*(1-u**12))*(1-f)+2.5*f
        x = edge[..., 0]*flare/.96
        z = front+1.7*f
        mesh.grid(SHELL, xyz(x, y, z), [0, 0, 1], 2+6*(1-f)**6)
        g = line(7)[:, None]
        mesh.grid(BASE, xyz(x[-1]*(1-.046*g*g), 2.5-1.7*g, z[-1]), [0, 0, 1], 3)
        bottom = xyz(x[-1]*.954, .8, z[-1])
        # Limit the last strip to the inside of the footprint.
        back = xyz(u*w[0]*.883*.954, .8, self.nose+1.71)
        mesh.grid(BASE, bottom*(1-g[...,None])+back*g[...,None], [0,-1,0], 2)
        f = f.T
        for sign in [-1, 1]:
            cap = self.top(sign, t)
            y = cap[..., 1]*(1-f)+2.5*f
            x = w*flare.T
            z = t+1.7*f*np.exp(-(t-self.nose)/8) - 6*f**2*smooth((t/self.length-.82)/.18)
            mesh.grid(SHELL, xyz(sign*x, y, z), [sign, 0, 0], 1+4*f**10)
            mesh.grid(BASE, xyz(sign*x[:, -1:]*(1-.046*g.T**2), 2.5-1.7*g.T, z[:, -1:]),
                      [sign, -1, 0], 2+6*(1-g.T)**6)
        mesh.grid(BASE, xyz(w*.883*.954*(2*line(23)-1), .8, z[:, -1:]), [0, -1, 0], 2)

    def sole(self, mesh):
        if not self.dpi:
            # The DPI selector is on the base. Two broad skates and a
            # sensor surround leave the middle clear for the controls.
            for t, w, d in [(.17, 21, 6), (.5, 6, 7.8), (.83, 21, 7)]:
                pad(mesh, BASE, xyz(0, .78, t*self.length), [w, 0, 0], [0, 0, d],
                    [0, -1, 0], 1, .74, 2.6)
            return
        # Pairing button, channel indicators and mode slide, viewed from below.
        for x, t, a, b in [(-15.8, 58.3, 2.6, 2.6), (15.7, 58, 2.4, 4.6),
                           (15.7, 58, 1.95, 2.0), (0, 58.3, 7, 9.5)]:
            pad(mesh, BASE, xyz(x, .78, t), [a, 0, 0], [0, 0, b], [0, -1, 0],
                1, .72 if x == 0 else .49 if b == 2 else .28, 2.5)
        # The front skate follows the swept nose. The back one is a U
        # around the hatch for the receiver.
        u = np.linspace(-1, 1, 91)[None, :]
        f = line(13)[:, None]
        outer = 8 + 12*u*u
        mesh.grid(BASE, xyz(22*u, .05, outer + (24-outer)*f), [0, -1, 0])
        a = np.pi/2*u
        mesh.grid(BASE, xyz((22-7*f)*np.sin(a), .05, 83+(23-7*f)*np.cos(a)), [0, -1, 0])

    def controls(self, mesh):
        # Rubber tread, radiused edges and inset hubs.
        a = line(241)[:, None]*2*np.pi
        x = np.array([-3.75, -3.75, -3.73, -3.63, -3.4, -3.1, -2.9, -2.7,
                      -2.2, -1.5, 0, 1.5, 2.2, 2.7, 2.9, 3.1, 3.4, 3.63, 3.73, 3.75, 3.75])
        r = np.array([.01, 8.25, 9.4, 9.7, 9.84, 9.84, 9.79, 9.94, 10, 10, 10,
                      10, 10, 9.94, 9.79, 9.84, 9.84, 9.7, 9.4, 8.25, .01])
        groove = (.5+.5*np.cos(60*a))**3*(abs(x)<2.9)
        r = r - .32*groove
        h = self.high(self.wheel)-4.85
        mesh.grid(2, xyz(x, h+r*np.cos(a), self.wheel+r*np.sin(a)),
                  xyz(0, np.cos(a), np.sin(a)), 1+5*groove)
        front, mid, back, y = self.thumb
        for part, lo, hi, slope in [(4, front, mid-.49, .19), (3, mid+.49, back, .055)]:
            t, length = (hi+lo)/2, (hi-lo)/2
            pos = xyz(self.width_at(t)*.988, y+(t-mid)*slope, t)
            pad(mesh, part, pos, [0, 2.6, 0], [0, length*slope, -length], [1, 0, 0], 1, 1.85, 5)
        if not self.dpi:
            pad(mesh, 5, xyz(12, .78, self.length*.54), [3, 0, 0], [0, 0, 3], [0, -1, 0], 1, .65, 2)
        self.sole(mesh)

    def build(self):
        mesh = Mesh()
        self.body(mesh)
        self.buttons(mesh)
        self.controls(mesh)
        return mesh.finish((self.width, self.height, self.length))


models = {
    # The U2 and U2 V2 photo outlines differ by at most two pixels at
    # 480 px. The palm prints and wheel trim are different. Measurements
    # of the grip and hump are estimates from the product views.
    "u2": Mouse(123.5, 64, 39.5, (23.5, 27.5, 29.65, 29.1, 28.6, 30.15, 32, 30.9, 25.3, 16.9, 8.9, .0002),
                (15.5, 21, 26.9, 32.2, 36.3, 39.5, 38.4, 35, 29, 21, 15.8, 11.8),
                13.8, 55.4, 0, 22.8, (37, 55, 73.5, 21.5)),
    # www.atk.store/products/vxe-mad-r-series-wireless-mouse
    "madr": Mouse(120.1, 63.2, 38.1, (24, 28.9, 30.15, 30.3, 30.1, 31, 31.6, 29.9, 25.1, 17.2, 9.25, .0002),
                  (14.7, 20.6, 26.5, 32.5, 36.5, 38.1, 37.6, 34.9, 29.9, 23.1, 16, 11.6),
                  12.5, 54.1, 3.25, 22.2, (36.6, 54, 71.6, 21.2)),

    # www.atk.store/products/vxe-dragonfly-v3-series-lightweight-wireless-mouse
    "v3": Mouse(116.6, 62.15, 38.2, (27, 28.8, 30.2, 31, 31.8, 31, 29, 26, 21, 14, 7, .0002),
                (14.5, 20.7, 27, 34.6, 37.9, 37.6, 35.9, 32.9, 27.8, 22, 17, 12),
                10, 54.5, 0, 22, (37, 55, 73, 21.8), 42.6),
}

if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("--keys", type=Path, required=True)
    parser.add_argument("models", choices=models, nargs="+")
    args = parser.parse_args()
    keys = publisher(args.keys)
    for name in args.models:
        publish(name, models[name].build(), keys)

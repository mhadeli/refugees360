import * as echarts from 'echarts';
import { feature } from 'topojson-client';
import worldAtlas from 'world-atlas/countries-110m.json';

let worldRegistered = false;

type Coord = [number, number];
type Ring = Coord[];
type PolygonCoords = Ring[];

function clipRingAtLon(ring: Ring, xBound: number, keepLess: boolean): Ring | null {
  const inside = (x: number) => (keepLess ? x <= xBound : x >= xBound);
  const out: Coord[] = [];
  for (let i = 0; i < ring.length - 1; i++) {
    const [x1, y1] = ring[i];
    const [x2, y2] = ring[i + 1];
    const in1 = inside(x1);
    const in2 = inside(x2);
    if (in1) out.push([x1, y1]);
    if (in1 !== in2 && x2 !== x1) {
      const t = (xBound - x1) / (x2 - x1);
      out.push([xBound, y1 + t * (y2 - y1)]);
    }
  }
  if (out.length < 3) return null;
  out.push(out[0]);
  return out;
}

function splitAntimeridianRing(ring: Ring): Ring[] {
  let hasJump = false;
  for (let i = 1; i < ring.length; i++) {
    if (Math.abs(ring[i][0] - ring[i - 1][0]) > 180) {
      hasJump = true;
      break;
    }
  }
  if (!hasJump) return [ring];

  const unwrapped: Ring = [ring[0]];
  for (let i = 1; i < ring.length; i++) {
    let [x, y] = ring[i];
    const prevX = unwrapped[i - 1][0];
    while (x - prevX > 180) x -= 360;
    while (x - prevX < -180) x += 360;
    unwrapped.push([x, y]);
  }

  let minX = Infinity;
  let maxX = -Infinity;
  for (const [x] of unwrapped) {
    if (x < minX) minX = x;
    if (x > maxX) maxX = x;
  }

  const pieces: Ring[] = [];
  if (maxX > 180) {
    const east = clipRingAtLon(unwrapped, 180, true);
    const west = clipRingAtLon(unwrapped, 180, false);
    if (east) pieces.push(east);
    if (west) pieces.push(west.map(([x, y]) => [x - 360, y]));
  } else if (minX < -180) {
    const west = clipRingAtLon(unwrapped, -180, false);
    const east = clipRingAtLon(unwrapped, -180, true);
    if (west) pieces.push(west);
    if (east) pieces.push(east.map(([x, y]) => [x + 360, y]));
  } else {
    pieces.push(unwrapped);
  }
  return pieces;
}

function fixWorldAntimeridian(geoJson: {
  type: string;
  features: Array<{
    id?: string | number;
    properties?: Record<string, unknown>;
    geometry: {
      type: string;
      coordinates: PolygonCoords | PolygonCoords[];
    };
  }>;
}) {
  return {
    ...geoJson,
    features: geoJson.features
      .filter((f) => String(f.id) !== '010')
      .map((f) => {
        const polys: PolygonCoords[] =
          f.geometry.type === 'Polygon'
            ? [f.geometry.coordinates as PolygonCoords]
            : (f.geometry.coordinates as PolygonCoords[]);

        let changed = false;
        const fixedPolys: PolygonCoords[] = [];
        for (const poly of polys) {
          const outer = poly[0];
          const splitOuter = splitAntimeridianRing(outer);
          if (splitOuter.length === 1 && splitOuter[0] === outer) {
            fixedPolys.push(poly);
          } else {
            changed = true;
            for (const piece of splitOuter) {
              fixedPolys.push([piece]);
            }
          }
        }

        if (!changed) return f;
        return {
          ...f,
          geometry: {
            type: 'MultiPolygon',
            coordinates: fixedPolys,
          },
        };
      }),
  };
}

/** Registers the antimeridian-fixed, Antarctica-free world map once in Apache ECharts. */
export function ensureWorldMapRegistered() {
  if (worldRegistered) return;
  const topology = worldAtlas as unknown as Parameters<typeof feature>[0] & {
    objects: { countries: Parameters<typeof feature>[1] };
  };
  const rawGeo = feature(topology, topology.objects.countries) as unknown as Parameters<
    typeof fixWorldAntimeridian
  >[0];
  const cleanGeo = fixWorldAntimeridian(rawGeo);
  echarts.registerMap('world', cleanGeo as unknown as Parameters<typeof echarts.registerMap>[1]);
  worldRegistered = true;
}

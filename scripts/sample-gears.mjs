/** Two meshing gears on a base plate, as a binary glTF file. Y is up, metres. */
export function gearsGlb(teeth = [24, 12]) {
  const meshes = [gear(teeth[0], 0.008), gear(teeth[1], 0.008), plate(0.076, 0.052, 0.006), pin(0.004, 0.02)];
  const chunks = [];
  const bufferViews = [];
  const accessors = [];
  let size = 0;
  const add = (array, accessor) => {
    const bytes = Buffer.from(array.buffer, array.byteOffset, array.byteLength);
    bufferViews.push({ buffer: 0, byteOffset: size, byteLength: bytes.length });
    accessors.push({ bufferView: bufferViews.length - 1, byteOffset: 0, ...accessor });
    chunks.push(bytes);
    size += bytes.length;
    return accessors.length - 1;
  };
  const colors = [
    [0.9, 0.55, 0.12],
    [0.15, 0.42, 0.85],
    [0.42, 0.46, 0.52],
    [0.75, 0.77, 0.8],
  ];
  const gltf = {
    asset: { version: '2.0', generator: 'UniView samples' },
    scene: 0,
    scenes: [{ name: 'Gear pair', nodes: [0] }],
    nodes: [
      { name: 'Gear pair', children: [1, 2, 3, 4, 5] },
      { name: 'Base plate', mesh: 2, translation: [0.016, -0.007, 0] },
      { name: 'Gear, 24 teeth', mesh: 0 },
      // Half a tooth further, so that the teeth fall between each other.
      { name: 'Gear, 12 teeth', mesh: 1, translation: [0.036, 0, 0], rotation: [0, Math.sin(Math.PI / 24), 0, Math.cos(Math.PI / 24)] },
      { name: 'Pin 1', mesh: 3 },
      { name: 'Pin 2', mesh: 3, translation: [0.036, 0, 0] },
    ],
    materials: colors.map((color) => ({ pbrMetallicRoughness: { baseColorFactor: [...color, 1], metallicFactor: 0.2, roughnessFactor: 0.6 } })),
    meshes: meshes.map((triangles, material) => {
      const positions = new Float32Array(triangles.flat(2));
      const normals = new Float32Array(triangles.flatMap((t) => Array(3).fill(normal(t)).flat()));
      const axis = (k, pick) => pick(...triangles.flat().map((p) => Math.fround(p[k])));
      const count = positions.length / 3;
      const POSITION = add(positions, {
        componentType: 5126,
        count,
        type: 'VEC3',
        min: [0, 1, 2].map((k) => axis(k, Math.min)),
        max: [0, 1, 2].map((k) => axis(k, Math.max)),
      });
      const NORMAL = add(normals, { componentType: 5126, count, type: 'VEC3' });
      return { primitives: [{ attributes: { POSITION, NORMAL }, material }] };
    }),
    accessors,
    bufferViews,
    buffers: [{ byteLength: size }],
  };
  return glb(gltf, Buffer.concat(chunks));
}

/** The larger gear with a hub, as a binary STL file with the colours of its triangles. Z is up, millimetres. */
export function gearStl() {
  const [orange, grey] = [[31, 18, 4], [20, 21, 23]].map(([r, g, b]) => 0x8000 | (r << 10) | (g << 5) | b);
  const angles = turns(72);
  const hub = ring(circle(0.008, angles), circle(0.004, angles), 0.018);
  const triangles = [...gear(24, 0.008).map((triangle) => [triangle, orange]), ...hub.map((triangle) => [triangle, grey])];
  const bytes = Buffer.alloc(84 + 50 * triangles.length);
  bytes.write('UniView sample: a gear with a hub', 0, 'latin1');
  bytes.writeUInt32LE(triangles.length, 80);
  triangles.forEach(([triangle, color], i) => {
    const at = 84 + 50 * i;
    const place = ([x, y, z]) => [x, -z, y].map((v) => v * 1000);
    const corners = triangle.map(place);
    [normal(corners), ...corners].flat().forEach((v, k) => bytes.writeFloatLE(v, at + 4 * k));
    bytes.writeUInt16LE(color, at + 48);
  });
  return bytes;
}

function glb(gltf, data) {
  const text = Buffer.from(JSON.stringify(gltf));
  const json = Buffer.concat([text, Buffer.alloc(-text.length & 3, ' ')]);
  const head = (length, type) => {
    const bytes = Buffer.alloc(8);
    bytes.writeUInt32LE(length, 0);
    bytes.write(type, 4, 'latin1');
    return bytes;
  };
  const start = Buffer.alloc(12);
  start.write('glTF', 0, 'latin1');
  start.writeUInt32LE(2, 4);
  start.writeUInt32LE(12 + 8 + json.length + 8 + data.length, 8);
  return Buffer.concat([start, head(json.length, 'JSON'), json, head(data.length, 'BIN\0'), data]);
}

function normal([a, b, c]) {
  const [u, v] = [b, c].map((p) => p.map((x, k) => x - a[k]));
  const n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
  const length = Math.hypot(...n) || 1;
  return n.map((x) => x / length);
}

/** A ring between two outlines with the same number of points, `height` thick. */
function ring(outer, inner, height) {
  const at = ([x, z], y) => [x, (y * height) / 2, z];
  const triangles = [];
  const quad = (a, b, c, d) => triangles.push([a, b, c], [a, c, d]);
  outer.forEach((p, i) => {
    const next = (i + 1) % outer.length;
    const [q, r, s] = [outer[next], inner[next], inner[i]];
    quad(at(p, 1), at(s, 1), at(r, 1), at(q, 1));
    quad(at(p, -1), at(q, -1), at(r, -1), at(s, -1));
    quad(at(p, -1), at(p, 1), at(q, 1), at(q, -1));
    quad(at(s, 1), at(s, -1), at(r, -1), at(r, 1));
  });
  return triangles;
}

const circle = (radius, angles) => angles.map((a) => [radius * Math.cos(a), radius * Math.sin(a)]);

/** A gear with module 2 mm around a 4 mm pin. */
function gear(teeth, height) {
  const radius = teeth / 1000;
  // Where a tooth starts, gets to its top, leaves it and ends.
  const tooth = [
    [-0.28, -0.0024],
    [-0.12, 0.0019],
    [0, 0.0019],
    [0.12, 0.0019],
    [0.28, -0.0024],
    [0.5, -0.0024],
  ];
  const points = Array.from({ length: teeth }, (_, i) => tooth.map(([turn, reach]) => [((i + turn) / teeth) * 2 * Math.PI, radius + reach])).flat();
  const outer = points.map(([angle, reach]) => [reach * Math.cos(angle), reach * Math.sin(angle)]);
  return ring(outer, circle(0.004, points.map(([angle]) => angle)), height);
}

const turns = (count) => Array.from({ length: count }, (_, i) => (i / count) * 2 * Math.PI);

function pin(radius, height) {
  const angles = turns(48);
  return ring(circle(radius, angles), circle(0, angles), height);
}

function plate(width, depth, height) {
  const corner = 0.008;
  const outline = turns(48).map((turn) => {
    const a = turn + Math.PI / 48;
    const place = (v, size) => v * corner + Math.sign(v) * (size / 2 - corner);
    return [place(Math.cos(a), width), place(Math.sin(a), depth)];
  });
  return ring(outline, outline.map(() => [0, 0]), height);
}

import { expect, test } from '@playwright/test';

/** The 3D samples, and what the demo says about their format. */
const MODELS = [
  ['gears.glb', 'GLB'],
  ['gear.stl', 'STL'],
  ['nist-ctc-01.stp', 'STEP'],
  ['nist-ftc-06.sldprt', 'SLDPRT'],
  ['nist-ctc-03.ipt', 'IPT'],
  ['nist-ctc-05.prt', 'Siemens NX'],
  ['nist-ctc-01.prt', 'Creo 10'],
  ['nist-ctc-03.catpart', 'CATPART'],
  ['nist-mtc-assembly.jt', 'JT'],
];

for (const [file, format] of MODELS) {
  test(`opens ${file} and its parts`, async ({ page }) => {
    const errors: string[] = [];
    page.on('console', (message) => {
      if (message.type() === 'error') errors.push(message.text());
    });
    page.on('pageerror', (error) => errors.push(error.message));

    await page.goto(`./?file=${file}`);
    await expect(page.locator('.info, .uv-problem').first()).toBeVisible({ timeout: 45_000 });
    await expect(page.locator('.info')).toContainText(format);

    await page.getByRole('button', { name: 'Parts', exact: true }).click();
    const part = page.locator('.uv-part').last();
    // Twice, as some mistakes only show when the first choice is cleaned up.
    for (const pressed of ['true', 'false']) {
      await part.locator('.uv-part-name').click();
      await expect(part.locator('.uv-part-name')).toHaveAttribute('aria-pressed', pressed);
    }
    await part.locator('.uv-part-eye').click();
    await expect(part).toHaveClass(/uv-layer-hidden/);
    await page.getByRole('button', { name: 'Show all' }).click();
    await expect(part).not.toHaveClass(/uv-layer-hidden/);
    await page.getByRole('button', { name: 'Edges', exact: true }).click();
    await page.getByRole('button', { name: 'Close parts' }).click();

    await expect(page.locator('.uv-problem')).toHaveCount(0);
    expect(errors).toEqual([]);
  });
}

test('a selected part opens in a panel of its own, which can be resized and closed', async ({ page }) => {
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  await page.goto('./?file=nist-mtc-assembly.jt');
  await expect(page.locator('.uv-coords')).toHaveText('152.4 × 101.6 × 107.7 mm', { timeout: 45_000 });
  const model = page.getByRole('group', { name: /^3D model/ });
  const part = page.locator('.uv-part-view');
  const width = async (at: typeof part) => (await at.boundingBox())!.width;
  const clickMiddle = async () => {
    const box = (await model.boundingBox())!;
    await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
  };
  const whole = await width(model);
  await clickMiddle();
  await expect(part.locator('.uv-part-view-name')).toHaveText('NIST mtc crada cover_23751');
  await expect(part.locator('.uv-part-view-size')).toHaveText('152.4 × 101.6 × 25.05 mm');
  expect(await width(part)).toBeCloseTo(whole / 2, -1);

  const edge = page.getByRole('separator');
  const at = (await edge.boundingBox())!;
  await page.mouse.move(at.x, at.y + 200);
  await page.mouse.down();
  await page.mouse.move(at.x - 150, at.y + 200, { steps: 3 });
  await page.mouse.up();
  expect(await width(part)).toBeCloseTo(whole / 2 + 150, -1);
  await edge.press('ArrowRight');
  expect(await width(part)).toBeCloseTo(whole * 0.45 + 150, -1);
  await edge.dblclick();
  expect(await width(part)).toBeCloseTo(whole / 2, -1);

  // Both are drawn, each in its own colours.
  await expect(page.locator('.uv-model-canvas')).toHaveCount(2);
  // A small part, chosen by its name.
  await page.getByRole('button', { name: 'Parts', exact: true }).click();
  await page.getByRole('button', { name: '91274A118 SHCS', exact: true }).first().click();
  await expect(part.locator('.uv-part-view-name')).toHaveText('91274A118 SHCS');
  await part.getByRole('button', { name: 'Find it in the model' }).click();
  await expect(page.locator('.uv-zoom-readout')).not.toHaveText('100%');
  await page.getByRole('button', { name: 'Close parts' }).click();
  // The level above it holds only the screw again: the next one is the assembly.
  await part.getByRole('button', { name: 'Show the assembly it is in' }).click();
  await expect(part.locator('.uv-part-view-name')).toHaveText('NIST mtc crada assembly');
  await expect(part.locator('.uv-part-view-size')).toHaveText('152.4 × 101.6 × 107.7 mm');
  // That is in nothing but the model.
  await part.getByRole('button', { name: 'Show the assembly it is in' }).click();
  await expect(page.locator('.uv-zoom-readout')).toHaveText('100%');

  // Closed, it comes back with the next click, or with the button.
  await part.getByRole('button', { name: 'Close part' }).click();
  await expect(part).toHaveCount(0);
  expect(await width(model)).toBe(whole);
  const button = page.getByRole('button', { name: 'Show the selected part on its own' });
  await button.click();
  await expect(part).toHaveCount(1);
  await button.click();
  await expect(part).toHaveCount(0);
  await expect(button).toHaveAttribute('aria-pressed', 'false');
  await button.click();
  await model.press('Escape');
  await expect(part).toHaveCount(0);
  await expect(page.locator('.uv-model-notes')).toHaveText('');
  expect(errors).toEqual([]);
});

test('a model turns with the cube, the keys and the mouse, also over the top', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' }); // each view at once
  await page.goto('./?file=nist-mtc-assembly.jt');
  await expect(page.locator('.uv-coords')).toHaveText(/mm$/, { timeout: 45_000 });
  const model = page.getByRole('group', { name: /^3D model/ });
  /** The middle column says where the up axis goes, the last one how far the top shows to the viewer. */
  const cube = () =>
    page.locator('.uv-view-cube-box').evaluate((box) => {
      const m = new DOMMatrix((box as HTMLElement).style.transform);
      return [m.m11, m.m32, m.m33].map((v) => Math.round(v * 100) / 100 + 0);
    });
  // The cube is placed a moment after the size is told. Until then it is not turned at all.
  await expect.poll(cube).not.toEqual([1, 0, 1]);
  const isometric = await cube();
  await page.getByRole('button', { name: 'Front view' }).press('Enter');
  await expect.poll(cube).toEqual([1, -1, 0]);
  await page.getByRole('button', { name: 'Turn left' }).click();
  await model.press('ArrowRight');
  await expect.poll(cube).toEqual([1, -1, 0]);
  await model.press('Home');
  await expect.poll(cube).toEqual(isometric);

  const box = (await model.boundingBox())!;
  const [x, y] = [box.x + box.width / 2 + 20, box.y + box.height / 2];
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x, y + 200, { steps: 4 });
  // The mark is where the pointer took the model.
  const mark = (await page.locator('.uv-model-pivot').boundingBox())!;
  expect(Math.abs(mark.x + mark.width / 2 - x)).toBeLessThan(2);
  expect(Math.abs(mark.y + mark.height / 2 - y)).toBeLessThan(2);
  await page.mouse.up();
  await expect(page.locator('.uv-model-pivot')).toBeHidden();
  await expect.poll(async () => (await cube())[1]).toBeGreaterThan(0); // upside down
});

test('the cube is as large as suits the view', async ({ page, browserName }) => {
  await page.goto('./?file=nist-ctc-01.stp');
  await expect(page.locator('.uv-coords')).toHaveText(/mm$/, { timeout: 45_000 });
  const cube = page.locator('.uv-view-cube');
  const sizeIn = async (width: number, height: number) => {
    await page.locator('.uv-split-pane').evaluate((pane, [w, h]) => {
      Object.assign((pane as HTMLElement).style, { flex: 'none', width: `${w}px`, height: `${h}px` });
    }, [width, height]);
    return cube.evaluate((element) => Math.round(element.getBoundingClientRect().width));
  };
  expect(await sizeIn(900, 600)).toBe(116);
  expect(await sizeIn(320, 600)).toBe(109);
  await expect(page.getByRole('button', { name: 'Turn left' })).toBeVisible();
  // In a card only the cube itself is left, and still leads to the views.
  expect(await sizeIn(320, 220)).toBe(64);
  await expect(page.getByRole('button', { name: 'Turn left' })).toBeHidden();
  const front = page.getByRole('button', { name: 'Front view' });
  // Playwright's WebKit for Windows paints the cube flat, with its bottom over the other sides.
  await (browserName === 'webkit' ? front.press('Enter') : front.click());
  await expect
    .poll(() => page.locator('.uv-view-cube-box').evaluate((box) => Math.round(new DOMMatrix((box as HTMLElement).style.transform).m11 * 100)))
    .toBe(100);
  await sizeIn(140, 120);
  await expect(cube).toBeHidden();
});

/** A STEP file of small pyramids in a row, or of an assembly of other files. */
function step(name: string, pyramids: number, parts: string[] = []): string {
  const lines = [
    "#1=PRODUCT('" + name + "','" + name + "','',());",
    "#2=PRODUCT_DEFINITION_FORMATION('','',#1);",
    "#3=PRODUCT_DEFINITION('','',#2,$);",
    "#4=PRODUCT_DEFINITION_SHAPE('','',#3);",
    "#5=SHAPE_DEFINITION_REPRESENTATION(#4,#6);",
    '#7=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.));',
    "#8=(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNIT_ASSIGNED_CONTEXT((#7))REPRESENTATION_CONTEXT('',''));",
  ];
  const solids: string[] = [];
  let next = 100;
  const add = (text: string) => {
    lines.push(`#${next}=${text};`);
    return `#${next++}`;
  };
  for (let i = 0; i < pyramids; i++) {
    const at = [[0, 0, 0], [10, 0, 0], [0, 10, 0], [0, 0, 10]];
    const points = at.map(([x, y, z]) => add(`CARTESIAN_POINT('',(${x + 20 * i}.,${y}.,${z}.))`));
    const faces = [[0, 2, 1], [0, 1, 3], [1, 2, 3], [2, 0, 3]].map((corners) => {
      const loop = add(`POLY_LOOP('',(${corners.map((k) => points[k]).join(',')}))`);
      return add(`FACE('',(${add(`FACE_OUTER_BOUND('',${loop},.T.)`)}))`);
    });
    solids.push(add(`FACETED_BREP('',${add(`CLOSED_SHELL('',(${faces.join(',')}))`)})`));
  }
  lines.push(`#6=FACETED_BREP_SHAPE_REPRESENTATION('',(${solids.join(',')}),#8);`);
  for (const part of parts) {
    const formation = add(`PRODUCT_DEFINITION_FORMATION('','',${add(`PRODUCT('${part}','${part}','',())`)})`);
    const document = add(`DOCUMENT_FILE('${part}.stp','',$,${add("DOCUMENT_TYPE('')")},'',$)`);
    const definition = add(`PRODUCT_DEFINITION_WITH_ASSOCIATED_DOCUMENTS('','',${formation},$,(${document}))`);
    add(`NEXT_ASSEMBLY_USAGE_OCCURRENCE('','','',#3,${definition},$)`);
  }
  return `ISO-10303-21;HEADER;FILE_SCHEMA(('AUTOMOTIVE_DESIGN'));ENDSEC;DATA;${lines.join('\n')}ENDSEC;END-ISO-10303-21;`;
}

const upload = (name: string, text: string) => ({ name, mimeType: 'model/step', buffer: Buffer.from(text) });

test('several workers draw a large STEP file', async ({ page }) => {
  const started: string[] = [];
  page.on('worker', (worker) => started.push(worker.url()));
  await page.goto('./');
  const text = step('row', 3000);
  expect(text.length).toBeGreaterThan(3e6 / 2);
  await page.locator('input[type=file]').setInputFiles(upload('row.stp', text));
  // All of them are there, from the first to the last.
  await expect(page.locator('.uv-coords')).toHaveText('59,990 × 10 × 10 mm', { timeout: 45_000 });
  await page.getByRole('button', { name: 'Parts', exact: true }).click();
  await expect(page.locator('.uv-part').first()).toContainText('row');
  expect(started.filter((url) => url.includes('model.worker')).length).toBeGreaterThan(1);
});

test('a model in one file grows on the screen while it is read', async ({ page }) => {
  // The parts that other workers draw wait until there is a picture without them.
  await page.addInitScript(() => {
    const held: { worker: Worker; go: () => void }[] = [];
    const post = Worker.prototype.postMessage;
    Worker.prototype.postMessage = function (this: Worker, ...args: unknown[]) {
      const go = () => Reflect.apply(post, this, args);
      // What comes after it waits too, so that the order stays the same.
      const isHeld = (args[0] as { type?: string })?.type === 'share' || held.some(({ worker }) => worker === this);
      if (isHeld) held.push({ worker: this, go });
      else go();
    };
    const release = () => {
      Worker.prototype.postMessage = post;
      return held.splice(0).map(({ go }) => go()).length;
    };
    Object.assign(window, { release });
  });
  await page.goto('./');
  await page.locator('input[type=file]').setInputFiles(upload('row.stp', step('row', 6000)));
  await expect(page.locator('.uv-coords')).toContainText('mm', { timeout: 45_000 });
  await expect(page.locator('.uv-model-notes')).toContainText('Loading model…');
  expect(await page.evaluate(() => (window as unknown as { release: () => number }).release())).toBeGreaterThan(0);
  await expect(page.locator('.uv-model-notes')).not.toContainText('Loading', { timeout: 45_000 });
  await expect(page.locator('.uv-coords')).toHaveText('119,990 × 10 × 10 mm');
});

test('an assembly gets its parts from the files it was opened with', async ({ page }) => {
  await page.goto('./');
  await page
    .locator('input[type=file]')
    .setInputFiles([
      upload('top.stp', step('top', 1, ['long', 'lost'])),
      upload('long.stp', step('long', 5)),
    ]);
  await expect(page.locator('.uv-coords')).toHaveText('90 × 10 × 10 mm', { timeout: 45_000 });
  await expect(page.locator('.uv-model-notes')).toHaveText('1 part is in files that are not loaded.');
});

test('more models open after one that left its worker with much memory', async ({ page }) => {
  // The page then replaces the worker, as it does after a file of some hundred megabytes.
  await page.addInitScript(() => {
    const workers: string[] = [];
    window.Worker = class extends Worker {
      constructor(url: string | URL, options?: WorkerOptions) {
        super(url, options);
        if (options?.name !== 'uniview-model') return;
        workers.push(options.name);
        this.addEventListener('message', ({ data }) => {
          if (data.type === 'model') data.memory = 1e9;
        });
      }
    };
    Object.assign(window, { workers });
  });
  const count = () => page.evaluate(() => (window as unknown as { workers: string[] }).workers.length);
  await page.goto('./');
  for (const parts of [3, 4, 5]) {
    const before = await count();
    await page.setInputFiles('input[type=file]', upload(`model-${parts}.step`, step('after', parts)));
    await expect(page.locator('.uv-coords')).toHaveText(`${20 * parts - 10} × 10 × 10 mm`, { timeout: 45_000 });
    await expect.poll(count).toBeGreaterThan(before);
  }
});

/** A glTF file with a wavy plate of 20,000 triangles that is there `count` times. */
function plates(count: number): string {
  const [steps, row] = [100, 101];
  const positions = new Float32Array(row * row * 3);
  const indices = new Uint32Array(steps * steps * 6);
  for (let i = 0; i < row * row; i++) {
    const [x, y] = [i % row, Math.floor(i / row)];
    positions.set([x / steps, y / steps, Math.sin(x / 9) / 20], i * 3);
    if (x < steps && y < steps) indices.set([i, i + 1, i + row, i + row, i + 1, i + row + 1], (y * steps + x) * 6);
  }
  const data = Buffer.concat([Buffer.from(positions.buffer), Buffer.from(indices.buffer)]);
  const across = Math.ceil(Math.sqrt(count));
  const nodes = Array.from({ length: count }, (_, i) => ({ mesh: 0, translation: [(i % across) * 1.2, Math.floor(i / across) * 1.2, 0] }));
  return JSON.stringify({
    asset: { version: '2.0' },
    scenes: [{ nodes: nodes.map((_, i) => i) }],
    nodes,
    meshes: [{ primitives: [{ attributes: { POSITION: 0 }, indices: 1 }] }],
    accessors: [
      { bufferView: 0, componentType: 5126, count: row * row, type: 'VEC3', min: [0, 0, -0.05], max: [1, 1, 0.05] },
      { bufferView: 1, componentType: 5125, count: indices.length, type: 'SCALAR' },
    ],
    bufferViews: [
      { buffer: 0, byteOffset: 0, byteLength: positions.byteLength },
      { buffer: 0, byteOffset: positions.byteLength, byteLength: indices.byteLength },
    ],
    buffers: [{ byteLength: data.length, uri: `data:application/octet-stream;base64,${data.toString('base64')}` }],
  });
}

test('a large model keeps all parts while it moves, with fewer triangles', async ({ page }) => {
  test.slow(); // without a graphics card, each full picture can take seconds
  await page.addInitScript(() => {
    /** Placed meshes and triangles of each picture. */
    const pictures: [number, number][] = [];
    let isReady = false;
    const { clear, drawElementsInstanced, getExtension } = WebGL2RenderingContext.prototype;
    // As in Firefox: each part is then drawn with a call of its own.
    WebGL2RenderingContext.prototype.getExtension = function (this: WebGL2RenderingContext, name: string) {
      return name === 'WEBGL_multi_draw' ? null : Reflect.apply(getExtension, this, [name]);
    } as typeof getExtension;
    WebGL2RenderingContext.prototype.clear = function (mask) {
      // The view of drawings, which gets ready meanwhile, has no depth.
      if (mask & WebGL2RenderingContext.DEPTH_BUFFER_BIT) pictures.push([0, 0]);
      clear.call(this, mask);
    };
    WebGL2RenderingContext.prototype.drawElementsInstanced = function (mode, count, type, offset, instances) {
      if (mode === WebGL2RenderingContext.TRIANGLES) {
        const picture = pictures.at(-1)!;
        picture[0] += instances;
        picture[1] += (count / 3) * instances;
      }
      drawElementsInstanced.call(this, mode, count, type, offset, instances);
    };
    window.Worker = class extends Worker {
      constructor(url: string | URL, options?: WorkerOptions) {
        super(url, options);
        this.addEventListener('message', ({ data }) => (isReady ||= data.type === 'simple'));
      }
    };
    Object.assign(window, { pictures, isReady: () => isReady });
  });
  type Page = { pictures: [number, number][]; isReady: () => boolean };
  // One part alone is not a picture for the screen: the view looks for what is under the pointer, also once in advance.
  const last = () => page.evaluate(() => (window as unknown as Page).pictures.filter(([parts]) => parts !== 1).at(-1));
  await page.goto('./');
  await page.setInputFiles('input[type=file]', { name: 'plates.gltf', mimeType: 'model/gltf+json', buffer: Buffer.from(plates(225)) });
  await expect(page.locator('.uv-coords')).toHaveText(/mm$/, { timeout: 45_000 });
  await expect.poll(() => page.evaluate(() => (window as unknown as Page).isReady()), { timeout: 45_000 }).toBe(true);
  // A quick picture with them comes first, and then the full one.
  const hasQuick = () => page.evaluate(() => (window as unknown as Page).pictures.some(([parts, triangles]) => parts === 225 && triangles < 2_300_000));
  await expect.poll(hasQuick, { timeout: 45_000 }).toBe(true);
  await expect.poll(last, { timeout: 45_000 }).toEqual([225, 4_500_000]);

  const box = (await page.locator('.uv-model-canvas').locator('..').boundingBox())!;
  await page.evaluate(() => ((window as unknown as Page).pictures.length = 0));
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width / 2 + 60, box.y + box.height / 2, { steps: 4 });
  // At rest, all of it is drawn again.
  await expect.poll(last, { timeout: 45_000 }).toEqual([225, 4_500_000]);
  await page.mouse.up();
  const drawn = await page.evaluate(() => (window as unknown as Page).pictures);
  // What is under the pointer is looked for in the parts that are there, and not in all.
  expect(drawn[0][0]).toBe(1);
  const moving = drawn.filter(([parts]) => parts !== 1).slice(0, -1);
  // Between two moves, a slow machine can already start with the full picture.
  expect(moving[0][1]).toBeLessThan(2_300_000);
  for (const [parts] of moving) expect(parts).toBe(225);
});

test('a model that was opened before opens without its file', async ({ page }) => {
  const text = step('kept', 9000);
  const requests: string[] = [];
  await page.route('**/samples/nist-ctc-01.stp', (route) => {
    requests.push(route.request().method());
    return route.fulfill({ body: text, headers: { etag: '"1"', 'content-type': 'model/step', 'content-length': String(text.length) } });
  });
  const size = '179,990 × 10 × 10 mm';
  const entries = () =>
    page.evaluate(
      () =>
        new Promise<number>((resolve) => {
          const open = indexedDB.open('uniview-models', 1);
          open.onupgradeneeded = () => ['entries', 'scenes', 'blocks'].forEach((name) => open.result.createObjectStore(name));
          open.onsuccess = () => {
            const count = open.result.transaction('entries').objectStore('entries').count();
            count.onsuccess = () => {
              open.result.close();
              resolve(count.result);
            };
          };
        }),
    );
  // Which files the 3D workers are given.
  await page.addInitScript(() => {
    const read: string[] = [];
    const post = Worker.prototype.postMessage;
    Worker.prototype.postMessage = function (this: Worker, ...args: unknown[]) {
      const { type, fileName } = (args[0] ?? {}) as { type?: string; fileName?: string };
      if (type === 'open' && fileName) read.push(fileName);
      Reflect.apply(post, this, args);
    };
    Object.assign(window, { read });
  });
  const read = () => page.evaluate(() => (window as unknown as { read: string[] }).read);

  await page.goto('./?file=nist-ctc-01.stp');
  await expect(page.locator('.uv-coords')).toHaveText(size, { timeout: 45_000 });
  expect(await read()).toEqual(['nist-ctc-01.stp']);
  await expect.poll(entries, { timeout: 20_000 }).toBe(1);

  await page.reload();
  await expect(page.locator('.uv-coords')).toHaveText(size, { timeout: 45_000 });
  await expect(page.locator('.info')).toContainText('STEP');
  expect(await read()).toEqual([]);
  // Its parts are there, and the file itself when it is asked for.
  await page.getByRole('button', { name: 'Parts', exact: true }).click();
  await expect(page.locator('.uv-part').first()).toBeVisible();
  const download = page.waitForEvent('download');
  await page.getByRole('button', { name: 'Download original file' }).click();
  const saved = await (await download).createReadStream();
  let bytes = 0;
  for await (const chunk of saved) bytes += (chunk as Buffer).length;
  expect(bytes).toBe(text.length);
  expect(requests).toHaveLength(3);
});

import { expect, test } from '@playwright/test';

/** The 3D samples, and what the demo says about their format. */
const MODELS = [
  ['gears.glb', 'GLB'],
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
    await expect(page.locator('.info, .error-text').first()).toBeVisible({ timeout: 45_000 });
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

    await expect(page.locator('.error-text')).toHaveCount(0);
    expect(errors).toEqual([]);
  });
}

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
  await expect(page.locator('.uv-coords')).toHaveText('90 × 10 × 10 mm');
  await expect(page.locator('.uv-model-notes')).toHaveText('1 part is in files that are not loaded.');
});

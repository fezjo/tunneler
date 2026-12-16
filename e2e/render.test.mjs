import assert from 'node:assert/strict';
import { PROBOJ_UI, runTest } from './harness.mjs';

const DPR = 1.25;

await runTest(
  'whole-number scaling is pixel perfect, and browser zoom does not re-fit the game',
  async ({ url, page }) => {
    const p = await page();
    await p.addInitScript(PROBOJ_UI);
    await p.goto(`${url}/?integer_scale=1&touch=0&seed=7`);
    for (let attempt = 0; attempt < 100; attempt++) {
      if (await p.evaluate(() => !document.querySelector('#lobby').hidden)) break;
      await p.click('#menu-play');
      await p.waitForTimeout(100);
    }
    await p.click('#lobby-mode-local');
    await p.waitForSelector('#lobby-start', { state: 'visible' });
    for (let i = 0; i < 2; i++) {
      await p.getByTitle('More local human').click();
      await p.waitForTimeout(100);
    }
    await p.click('#lobby-start');
    await p.waitForFunction(() => document.getElementById('status').textContent.includes('round'), null, {
      timeout: 20000,
    });

    await p.keyboard.press('Backquote');
    await p.waitForTimeout(200);
    await p.evaluate(() => {
      document.getElementById('palette').style.display = 'none';
      const canvas = [...document.querySelectorAll('.panes canvas')].find(
        (pane) => pane.offsetParent !== null,
      );
      window.__frozen = canvas.getContext('2d').getImageData(0, 0, canvas.width, canvas.height).data;
    });
    await p.waitForTimeout(200);

    const panes = await p.evaluate(() =>
      [...document.querySelectorAll('.panes canvas')]
        .filter((canvas) => canvas.offsetParent !== null)
        .map((canvas) => {
          const rect = canvas.getBoundingClientRect();
          return { bitmap: [canvas.width, canvas.height], rect: [rect.width, rect.height] };
        }),
    );
    for (const [i, pane] of panes.entries()) {
      const scaleX = (pane.rect[0] * DPR) / pane.bitmap[0];
      const scaleY = (pane.rect[1] * DPR) / pane.bitmap[1];
      assert.ok(
        Math.abs(scaleX - Math.round(scaleX)) < 0.01 && Math.abs(scaleY - scaleX) < 0.01,
        `pane ${i} is shown at ${scaleX}x${scaleY} device pixels per game pixel`,
      );
    }

    const shot = await p.locator('.panes canvas:visible').first().screenshot();
    const result = await p.evaluate(async (png) => {
      const canvas = [...document.querySelectorAll('.panes canvas')].find(
        (pane) => pane.offsetParent !== null,
      );
      const rect = canvas.getBoundingClientRect();
      const dpr = devicePixelRatio;
      const data = canvas.getContext('2d').getImageData(0, 0, canvas.width, canvas.height).data;
      let same = data.length === window.__frozen.length;
      for (let i = 0; same && i < data.length; i++) same = data[i] === window.__frozen[i];

      const image = new Image();
      image.src = 'data:image/png;base64,' + png;
      await image.decode();
      const off = document.createElement('canvas');
      off.width = image.width;
      off.height = image.height;
      const ctx = off.getContext('2d');
      ctx.drawImage(image, 0, 0);
      const pixels = ctx.getImageData(0, 0, image.width, image.height).data;

      const scaleX = (rect.width * dpr) / canvas.width;
      const scaleY = (rect.height * dpr) / canvas.height;
      const size = Math.round(scaleX);
      const colors = new Set();
      for (let i = 0; i < data.length; i += 4 * 257) {
        colors.add((data[i] << 16) | (data[i + 1] << 8) | data[i + 2]);
      }
      let best = null;
      for (let dx = 0; dx < size; dx++) {
        for (let dy = 0; dy < size; dy++) {
          let bad = 0;
          let edgeBad = 0;
          let fits = true;
          for (let y = 0; y < canvas.height && fits; y++) {
            for (let x = 0; x < canvas.width; x++) {
              const edge = x === 0 || y === 0 || x === canvas.width - 1 || y === canvas.height - 1;
              for (let py = 0; py < size; py++) {
                for (let px = 0; px < size; px++) {
                  const sx = dx + x * size + px;
                  const sy = dy + y * size + py;
                  if (sx >= image.width || sy >= image.height) {
                    fits = false;
                    break;
                  }
                  const a = (y * canvas.width + x) * 4;
                  const b = (sy * image.width + sx) * 4;
                  if (data[a] !== pixels[b] || data[a + 1] !== pixels[b + 1] || data[a + 2] !== pixels[b + 2]) {
                    if (edge) edgeBad++;
                    else bad++;
                  }
                }
                if (!fits) break;
              }
              if (!fits) break;
            }
          }
          if (fits && (best === null || bad < best.bad)) best = { bad, edgeBad, dx, dy };
        }
      }
      return {
        same,
        dpr,
        colors: colors.size,
        scaleX,
        scaleY,
        size,
        best,
        shot: [image.width, image.height],
        fb: [canvas.width, canvas.height],
      };
    }, shot.toString('base64'));

    assert.equal(result.dpr, DPR);
    assert.ok(result.colors > 2, `the pane only shows ${result.colors} distinct colours`);
    assert.ok(
      Math.abs(result.scaleX - Math.round(result.scaleX)) < 0.01 &&
        Math.abs(result.scaleY - result.scaleX) < 0.01,
      `pane scale is ${result.scaleX}x${result.scaleY} device pixels per game pixel`,
    );
    assert.ok(result.same, 'the pane moved while the screenshot was taken');
    assert.ok(result.best !== null, 'the screenshot does not contain the whole pane');
    assert.equal(
      result.best.bad,
      0,
      `${result.best.bad} interior device pixels differ from the pane bitmap (${JSON.stringify(result)})`,
    );

    const layout = await p.evaluate(() => {
      const rect = document.getElementById('frame').getBoundingClientRect();
      return [rect.width, rect.height];
    });
    const cdp = await p.context().newCDPSession(p);
    await cdp.send('Emulation.setPageScaleFactor', { pageScaleFactor: 2 });
    await p.waitForTimeout(300);
    const pinched = await p.evaluate(() => {
      const rect = document.getElementById('frame').getBoundingClientRect();
      return { scale: visualViewport.scale, layout: [rect.width, rect.height] };
    });
    assert.ok(pinched.scale > 1, `pinch zoom did not apply: ${pinched.scale}`);
    assert.deepEqual(pinched.layout, layout, 'the game re-fit itself while pinch-zoomed');

    await cdp.send('Emulation.setPageScaleFactor', { pageScaleFactor: 1 });
    await p.waitForTimeout(200);
    const zoom = async (scale) => {
      await cdp.send('Emulation.setDeviceMetricsOverride', {
        width: Math.round((1970 * DPR) / scale),
        height: Math.round((1562 * DPR) / scale),
        deviceScaleFactor: scale,
        mobile: false,
      });
      await p.waitForTimeout(300);
      return p.evaluate(() => {
        // Device pixels, so the figure does not move with devicePixelRatio alone.
        const rect = document.getElementById('frame').getBoundingClientRect();
        return { dpr: devicePixelRatio, frame: [rect.width * devicePixelRatio, rect.height * devicePixelRatio] };
      });
    };
    const zoomed = await zoom(1.5);
    const zoomedMore = await zoom(1.75);
    assert.equal(zoomed.dpr, 1.5);
    assert.equal(zoomedMore.dpr, 1.75);
    for (const [i, want] of zoomed.frame.entries()) {
      assert.ok(
        Math.abs(zoomedMore.frame[i] - want) <= 2,
        `the game re-laid-out while browser-zoomed: ${JSON.stringify([zoomed.frame, zoomedMore.frame])}`,
      );
    }
  },
  { context: { viewport: { width: 1970, height: 1562 }, deviceScaleFactor: DPR } },
);

// Run against the local web build after scripts/dev-web.sh has started.
const { chromium } = require("@playwright/test");
const { mkdir } = require("node:fs/promises");
const path = require("node:path");

async function review() {
  const output = process.argv[2] || "target/wood-review";
  await mkdir(output, { recursive: true });
  const browser = await chromium.launch({
    executablePath: process.env.CHROME,
    args: ["--enable-unsafe-swiftshader", "--use-angle=swiftshader"],
  });
  const errors = [];
  try {
    const page = await browser.newPage({ viewport: { width: 1280, height: 800 } });
    page.setDefaultTimeout(90000);
    page.on("pageerror", error => errors.push(error.message));
    page.on("response", response => {
      if (response.status() >= 400 && response.url().includes("/voxel_materials/")) {
        errors.push(response.url());
      }
    });
    const port = process.env.AETHER_WEB_PORT || 8080;
    await page.goto(`http://127.0.0.1:${port}/game/shipwright/`);
    await page.waitForSelector("canvas.is-visible");
    // The canvas is visible before Bevy finishes compiling pipelines.
    await page.waitForTimeout(3500);
    async function capture(name) {
      await page.waitForTimeout(1700);
      await page.screenshot({ path: path.join(output, name + ".png") });
      console.log("Captured", name);
    }
    await page.keyboard.press("h");
    await capture("wood");
    await page.keyboard.press("h");
    await page.keyboard.press("b");
    await capture("surface");
    await page.keyboard.press("b");
    await page.keyboard.press("h");
    await page.mouse.move(640, 350);
    await page.mouse.down();
    await page.mouse.move(845, 385);
    await page.mouse.up();
    await page.mouse.move(5, 5);
    await capture("orbit");
    if (errors.length) throw new Error(errors.join("\n"));
  } finally {
    await browser.close();
  }
}

review().catch(error => {
  console.error(error);
  process.exitCode = 1;
});

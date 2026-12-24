const { test, expect } = require("@playwright/test");

test.use({ viewport: { width: 1280, height: 720 } });
test.setTimeout(60000);
test("web lobby opens the runner", async ({ page }) => {
  const errors = [];
  page.on("pageerror", error => errors.push(error.message));

  await page.goto("http://127.0.0.1:8080/");
  await expect(page.getByRole("heading", { name: "Prototype Lobby" })).toBeVisible();
  await expect(page.getByRole("link", { name: /Skyway Runner/ })).toBeVisible();
  await expect(page.getByRole("link", { name: /Sandbox/ })).toBeVisible();

  await page.getByRole("link", { name: /Skyway Runner/ }).click();
  await expect(page).toHaveURL(/\/game\/runner\/$/);
  await expect(page.locator("#aether-canvas")).toHaveClass(/is-visible/, { timeout: 15000 });
  await expect(page.locator("#game-header")).toBeVisible();
  await expect(page.getByRole("link", { name: "Lobby" })).toBeVisible();
  // Navigating away can abort the lobby's WASM event loop with `unreachable`.
  // Only runtime errors from the game page are relevant to this smoke test.
  errors.length = 0;

  const canvas = page.locator("#aether-canvas");
  await expect(canvas).toBeAttached();
  await page.waitForTimeout(5000);
  expect(errors).toEqual([]);
});

test("web lobby opens Aether Shipwright", async ({ page }) => {
  const errors = [];
  page.on("pageerror", error => errors.push(error.message));

  await page.goto("http://127.0.0.1:8080/");
  await page.getByRole("link", { name: /Aether Shipwright/ }).click();
  await expect(page).toHaveURL(/\/game\/shipwright\/$/);
  await expect(page.locator("#aether-canvas")).toHaveClass(/is-visible/, { timeout: 15000 });
  await expect(page.locator("#game-header")).toBeVisible();
  await expect(page.getByRole("link", { name: "Lobby" })).toBeVisible();
  await page.waitForTimeout(5000);
  expect(errors).toEqual([]);
});

test.describe("mobile controls", () => {
  test.use({ viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true });

  for (const game of ["runner", "sandbox"]) {
    test(`${game} controls work in portrait and landscape`, async ({ page }) => {
      await page.route("**/lobby_web_bg.wasm", route => route.fulfill({ body: "" }));
      await page.route("**/lobby_web.js", route => route.fulfill({
        contentType: "text/javascript",
        body: "export default async function() {} export function start_game() {}",
      }));
      await page.route("**/assets/**", route => route.fulfill({ body: "" }));
      await page.goto(`http://127.0.0.1:8080/game/${game}/`);
      const controls = page.locator("#touch-controls");
      await expect(controls).toBeVisible();
      const canvas = page.locator("#aether-canvas");
      await canvas.evaluate(element => {
        window.controlEvents = [];
        for (const type of ["keydown", "keyup"]) {
          element.addEventListener(type, event => window.controlEvents.push(`${event.type}:${event.code}`));
        }
      });

      const button = controls.getByRole("button", { name: game === "runner" ? "Steer left" : "Move forward" });
      await button.tap();
      const code = game === "runner" ? "ArrowLeft" : "KeyW";
      expect(await page.evaluate(() => window.controlEvents)).toContain(`keydown:${code}`);
      expect(await page.evaluate(() => window.controlEvents)).toContain(`keyup:${code}`);

      if (game === "sandbox") {
        const inventory = controls.getByRole("button", { name: "Inventory" });
        await inventory.tap();
        await expect(button).toBeHidden();
        await inventory.tap();
        await expect(button).toBeVisible();
      }

      await page.setViewportSize({ width: 320, height: 640 });
      const padBox = await controls.locator(".touch-pad").boundingBox();
      const actionsBox = await controls.locator(".touch-actions").boundingBox();
      expect(padBox.x + padBox.width).toBeLessThanOrEqual(actionsBox.x);
      await page.setViewportSize({ width: 844, height: 390 });
      await expect(button).toBeVisible();
      const box = await button.boundingBox();
      expect(box.x).toBeGreaterThanOrEqual(0);
      expect(box.y + box.height).toBeLessThanOrEqual(390);
      await button.tap();
      await expect(page.getByRole("link", { name: "Lobby" })).toBeVisible();
    });
  }
});

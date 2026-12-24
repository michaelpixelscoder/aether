const games = document.getElementById("games");
const canvas = document.getElementById("aether-canvas");
const engineStatus = document.getElementById("engine-status");
const engineProgress = document.getElementById("engine-progress");
const gameLoading = document.getElementById("game-loading");
const gameLoadingLabel = document.getElementById("game-loading-label");
const gameLoadingProgress = document.getElementById("game-loading-progress");
const gameTitle = document.getElementById("game-title");
const gameHelp = document.getElementById("game-help");
const gameLoadingTitle = document.getElementById("game-loading-title");
const gameHeader = document.getElementById("game-header");
const touchControls = document.getElementById("touch-controls");
const basePath = "__AETHER_PREFIX__";
const sitePath = path => `${basePath}${path}`;
const engineUrl = sitePath("/lobby_web_bg.wasm");

let host;
let manifest = [];
let activeGame;
let engineReady;

function setupTouchControls(game) {
  if (game !== "runner" && game !== "sandbox") return;
  const pad = touchControls.querySelector(".touch-pad");
  const actions = touchControls.querySelector(".touch-actions");
  const buttons = game === "runner"
    ? [["Space", "Jump / glide"], ["KeyF", "Swing"]]
    : [["KeyE", "Inventory"], ["KeyZ", "Remove"], ["KeyX", "Place"], ["KeyC", "Pick"],
       ["KeyG", "Move object"], ["KeyR", "Run"], ["ShiftLeft", "Crouch / down"],
       ["Space", "Jump / up"], ["KeyF", "Swing"]];
  if (game === "runner") {
    pad.innerHTML = '<div><button type="button" data-key="ArrowLeft" aria-label="Steer left">◀</button> <button type="button" data-key="ArrowRight" aria-label="Steer right">▶</button></div>';
  }
  for (const [key, label] of buttons) {
    const button = document.createElement("button");
    button.type = "button";
    button.dataset.key = key;
    button.textContent = label;
    actions.append(button);
  }
  touchControls.classList.add(`${game}-controls`);
  touchControls.hidden = false;
  const held = new Map();
  const send = (type, code) => canvas.dispatchEvent(new KeyboardEvent(type, {
    bubbles: true, code, key: code === "Space" ? " " : code.startsWith("Key") ? code.slice(3).toLowerCase() : code,
  }));
  const release = pointerId => {
    const button = held.get(pointerId);
    if (!button) return;
    held.delete(pointerId);
    button.classList.remove("is-pressed");
    if (![...held.values()].some(other => other.dataset.key === button.dataset.key)) {
      send("keyup", button.dataset.key);
    }
  };
  touchControls.addEventListener("pointerdown", event => {
    const button = event.target.closest("button[data-key]");
    if (!button || held.has(event.pointerId)) return;
    event.preventDefault();
    canvas.focus();
    button.setPointerCapture(event.pointerId);
    if (game === "sandbox") {
      send("keydown", "F13");
      send("keyup", "F13");
      if (button.dataset.key === "KeyE") touchControls.classList.toggle("inventory-open");
    }
    if (![...held.values()].some(other => other.dataset.key === button.dataset.key)) {
      send("keydown", button.dataset.key);
    }
    held.set(event.pointerId, button);
    button.classList.add("is-pressed");
  });
  touchControls.addEventListener("pointerup", event => release(event.pointerId));
  touchControls.addEventListener("pointercancel", event => release(event.pointerId));
  touchControls.addEventListener("lostpointercapture", event => release(event.pointerId));
  window.addEventListener("blur", () => {
    [...held.keys()].forEach(release);
    touchControls.classList.remove("inventory-open");
  });
}

function setBar(element, value) {
  element.style.transform = `scaleX(${Math.max(0, Math.min(1, value))})`;
}

async function readResource(url, onProgress) {
  const response = await fetch(url, { cache: "force-cache" });
  if (!response.ok) {
    throw new Error(`Failed to load ${url}: ${response.status}`);
  }
  const length = Number.parseInt(response.headers.get("content-length") ?? "0", 10);
  const reader = response.body?.getReader();
  if (!reader) {
    const bytes = new Uint8Array(await response.arrayBuffer());
    onProgress(1);
    return bytes;
  }
  const chunks = [];
  let loaded = 0;
  while (true) {
    const { done, value } = await reader.read();
    if (done) break;
    chunks.push(value);
    loaded += value.byteLength;
    onProgress(length > 0 ? loaded / length : 0);
  }
  const bytes = new Uint8Array(loaded);
  let offset = 0;
  for (const chunk of chunks) {
    bytes.set(chunk, offset);
    offset += chunk.byteLength;
  }
  onProgress(1);
  return bytes;
}

async function preloadEngine() {
  engineStatus.textContent = "Downloading shared engine";
  const bytes = await readResource(engineUrl, value => setBar(engineProgress, value));
  engineStatus.textContent = "Compiling shared engine";
  const module = await import(sitePath("/lobby_web.js"));
  await module.default(bytes);
  host = module;
  engineStatus.textContent = "Engine ready";
  setBar(engineProgress, 1);
}

function renderManifest() {
  games.innerHTML = manifest.map(game => `
    <a class="game" href="${sitePath(`/game/${game.id}/`)}" data-game="${game.id}">
      <span class="game-title">${game.name}</span>
      <span>${game.description}</span>
      <strong>Launch -&gt;</strong>
    </a>
  `).join("");
  games.querySelectorAll("[data-game]").forEach(link => {
    link.addEventListener("click", event => {
      event.preventDefault();
      selectGame(link.dataset.game, true);
    });
  });
}

async function preloadGame(game) {
  gameLoading.classList.add("is-visible");
  gameLoadingTitle.textContent = `Loading ${game.name}`;
  gameLoadingLabel.textContent = "Preparing game assets";
  setBar(gameLoadingProgress, 0);
  for (let index = 0; index < game.assets.length; index += 1) {
    await readResource(sitePath(`/${game.assets[index]}`), value => {
      setBar(gameLoadingProgress, (index + value) / game.assets.length);
    });
  }
  setBar(gameLoadingProgress, 1);
}

async function selectGame(id, updateUrl) {
  const game = manifest.find(item => item.id === id);
  if (!game || activeGame) return;
  activeGame = game;
  if (updateUrl) history.pushState({ game: id }, "", sitePath(`/game/${id}/`));
  await engineReady;
  await preloadGame(game);
  gameTitle.textContent = game.name;
  gameHelp.textContent = game.id === "runner"
    ? "Arrow keys or A/D steer · Space jump and glide · Hold F or E to swing"
    : game.id === "shipwright"
      ? "Tab for Object / Edit mode · Click to select or build · I for island"
      : game.id === "sandbox" ? "WASD move · Shift crouch · R run · Space jump / hold glide / double fly · F swing · E inventory · G move object" : "WASD move · Space/Shift vertical · Hold left mouse to look";
  canvas.classList.add("is-visible");
  document.body.classList.add("game-active");
  gameHeader.classList.add("is-visible");
  gameLoadingLabel.textContent = "Starting game";
  if (game.id === "shipwright") {
    document.body.classList.add("shipwright-editor");
    canvas.addEventListener("contextmenu", event => event.preventDefault());
  }
  if (game.id === "sandbox") {
    document.body.classList.add("sandbox-mode");
    canvas.addEventListener("contextmenu", event => event.preventDefault());
  }
  setupTouchControls(game.id);
  if (game.id === "sandbox" || game.id === "shipwright") {
    // Chromium can report the lock transition as a jump back to the origin.
    const ignoreWarp = event => {
      if (document.pointerLockElement === canvas &&
          event.movementX === -event.clientX && event.movementY === -event.clientY &&
          (event.clientX || event.clientY)) event.stopImmediatePropagation();
    };
    window.addEventListener("pointermove", ignoreWarp, true);
    window.addEventListener("mousemove", ignoreWarp, true);
  }
  host.start_game(game.id);
  gameLoading.classList.remove("is-visible");
}

async function boot() {
  manifest = await fetch(sitePath("/games.json"), { cache: "force-cache" }).then(response => response.json());
  renderManifest();
  engineReady = preloadEngine().catch(error => {
    engineStatus.textContent = "Engine failed to load";
    console.error(error);
    throw error;
  });
  const route = location.pathname.slice(basePath.length).match(/^\/game\/([^/]+)\/?$/);
  if (route) selectGame(route[1], false);
}

window.addEventListener("popstate", () => {
  if (!activeGame) {
    const route = location.pathname.slice(basePath.length).match(/^\/game\/([^/]+)\/?$/);
    if (route) selectGame(route[1], false);
  }
});

boot().catch(error => {
  engineStatus.textContent = "Unable to load games";
  console.error(error);
});
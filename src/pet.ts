import "./pet.css";
import { invoke } from "@tauri-apps/api/core";
import { emit, emitTo, listen } from "@tauri-apps/api/event";
import { moodOf, subscribe, type Snapshot } from "./shared";

// Tamanho da janela do mascote (igual ao tauri.conf.json / lib.rs).
const PET_W = 132;
const PET_H = 96;
// Margens transparentes em volta do desenho: as bordas "reais" do bichinho.
const EDGE = { left: 22, right: 22, top: 30, bottom: 8 };

const DRAG_THRESHOLD = 4; // px até um clique virar arrasto
const FRICTION = 1.8; // quanto maior, mais rápido ele para depois de arremessado
const BOUNCE = 0.55; // energia que sobra ao quicar na borda
const MIN_THROW = 250; // px/s abaixo disso ele só é solto, não arremessado
const MAX_SPEED = 6000;

// Pixel-art em unidades de 5,5px. Corpo, bracinhos, perninhas e olhos ficam
// em grupos separados para o CSS animar cada parte; os "props" aparecem por humor.
const ORANGE = "#d97757";
const DARK = "#1d1d1f";
const SPRITE = `
<svg id="sprite" viewBox="0 0 24 17.45" width="${PET_W}" height="${PET_H}" shape-rendering="crispEdges">
  <g id="clone" class="prop">
    <rect x="0.8" y="11.6" width="3.4" height="2.4" fill="${ORANGE}" opacity=".85"/>
    <rect x="1.5" y="12.3" width=".5" height=".8" fill="${DARK}"/>
    <rect x="3" y="12.3" width=".5" height=".8" fill="${DARK}"/>
    <rect x="1.2" y="14" width=".5" height=".9" fill="${ORANGE}" opacity=".85"/>
    <rect x="3.3" y="14" width=".5" height=".9" fill="${ORANGE}" opacity=".85"/>
  </g>
  <g id="body">
    <g id="legs" fill="${ORANGE}">
      <rect class="leg l1" x="7" y="14" width="1" height="2"/>
      <rect class="leg l2" x="9" y="14" width="1" height="2"/>
      <rect class="leg l3" x="14" y="14" width="1" height="2"/>
      <rect class="leg l4" x="16" y="14" width="1" height="2"/>
    </g>
    <rect id="arm-l" class="arm" x="4" y="9" width="2" height="2" fill="${ORANGE}"/>
    <rect id="arm-r" class="arm" x="18" y="9" width="2" height="2" fill="${ORANGE}"/>
    <rect id="torso" x="6" y="6" width="12" height="8" fill="${ORANGE}"/>
    <g id="eyes" fill="${DARK}">
      <rect x="9" y="8" width="1" height="2"/>
      <rect x="14" y="8" width="1" height="2"/>
    </g>
    <g id="eyes-closed" fill="${DARK}">
      <rect x="8.5" y="9.3" width="2" height=".5"/>
      <rect x="13.5" y="9.3" width="2" height=".5"/>
    </g>
    <g id="eyes-happy" fill="${DARK}">
      <rect x="8.4" y="9.2" width=".6" height=".6"/><rect x="9" y="8.6" width=".6" height=".6"/><rect x="9.6" y="9.2" width=".6" height=".6"/>
      <rect x="13.4" y="9.2" width=".6" height=".6"/><rect x="14" y="8.6" width=".6" height=".6"/><rect x="14.6" y="9.2" width=".6" height=".6"/>
    </g>
    <g id="eyes-x" fill="${DARK}">
      <rect x="8.5" y="8.2" width=".6" height=".6"/><rect x="9.9" y="8.2" width=".6" height=".6"/><rect x="9.2" y="8.9" width=".6" height=".6"/>
      <rect x="8.5" y="9.6" width=".6" height=".6"/><rect x="9.9" y="9.6" width=".6" height=".6"/>
      <rect x="13.5" y="8.2" width=".6" height=".6"/><rect x="14.9" y="8.2" width=".6" height=".6"/><rect x="14.2" y="8.9" width=".6" height=".6"/>
      <rect x="13.5" y="9.6" width=".6" height=".6"/><rect x="14.9" y="9.6" width=".6" height=".6"/>
    </g>
    <g id="book" class="prop">
      <rect x="7.6" y="11.2" width="4.3" height="3" fill="#f4efe4"/>
      <rect x="12.1" y="11.2" width="4.3" height="3" fill="#f4efe4"/>
      <rect x="11.9" y="11.2" width=".2" height="3" fill="#8a7b66"/>
      <rect x="8.3" y="12" width="3" height=".3" fill="#bdb3a3"/><rect x="8.3" y="12.8" width="2.4" height=".3" fill="#bdb3a3"/>
      <rect x="12.7" y="12" width="3" height=".3" fill="#bdb3a3"/><rect x="12.7" y="12.8" width="2.2" height=".3" fill="#bdb3a3"/>
    </g>
    <g id="keys" class="prop">
      <rect x="5.5" y="13.4" width="13" height="1.4" fill="#2c2c31"/>
      <rect x="6.2" y="13.7" width="11.6" height=".35" fill="#55555d"/>
      <rect x="6.2" y="14.25" width="11.6" height=".35" fill="#45454c"/>
    </g>
  </g>
  <g id="term" class="prop">
    <rect x="19" y="2.4" width="4.8" height="3.8" fill="#151518" stroke="#5a5a62" stroke-width=".25"/>
    <rect x="19.5" y="3.1" width=".5" height=".5" fill="${ORANGE}"/>
    <rect class="term-line t1" x="20.3" y="3.15" width="2.8" height=".4" fill="#9be59b"/>
    <rect class="term-line t2" x="19.5" y="4.1" width="3.4" height=".4" fill="#c9c9cf"/>
    <rect class="term-cursor" x="19.5" y="5.1" width=".6" height=".5" fill="#f2f2f3"/>
  </g>
  <g id="glass" class="prop">
    <circle cx="21.2" cy="7.2" r="1.6" fill="rgba(180,220,255,.25)" stroke="#e8e8ea" stroke-width=".45"/>
    <rect x="19.6" y="8.6" width=".7" height="1.8" fill="#8b6b4a" transform="rotate(40 20 9.5)"/>
  </g>
  <g id="globe" class="prop">
    <circle cx="21.3" cy="4.4" r="2" fill="#3b82c4"/>
    <ellipse id="meridian" cx="21.3" cy="4.4" rx="1" ry="2" fill="none" stroke="#bfe0ff" stroke-width=".3"/>
    <rect x="19.3" y="4.25" width="4" height=".3" fill="#bfe0ff"/>
  </g>
  <g id="dots" class="prop" fill="#d6d6da">
    <rect class="d1" x="9.6" y="2.6" width="1" height="1"/>
    <rect class="d2" x="11.5" y="2.6" width="1" height="1"/>
    <rect class="d3" x="13.4" y="2.6" width="1" height="1"/>
  </g>
  <g id="bang" class="prop" fill="#fbbf24">
    <rect x="11.5" y="0.4" width="1.1" height="3.2"/>
    <rect x="11.5" y="4.1" width="1.1" height="1.1"/>
  </g>
  <g id="zzz" class="prop" fill="#a9a9b3" font-family="ui-monospace, Menlo, monospace" font-weight="700">
    <text class="z1" x="18.5" y="5.2" font-size="2.6">z</text>
    <text class="z2" x="20.6" y="2.9" font-size="2">z</text>
  </g>
  <g id="stars" class="prop" fill="#fde047">
    <g class="st st1"><rect x="11.75" y="2.6" width=".5" height="1.6"/><rect x="11.2" y="3.15" width="1.6" height=".5"/></g>
    <g class="st st2"><rect x="11.8" y="2.7" width=".4" height="1.3"/><rect x="11.35" y="3.15" width="1.3" height=".4"/></g>
    <g class="st st3"><rect x="11.75" y="2.6" width=".5" height="1.6"/><rect x="11.2" y="3.15" width="1.6" height=".5"/></g>
  </g>
  <g id="suitcase" class="prop">
    <g id="items">
      <rect class="it1" x="7.4" y="9.4" width="2.2" height="1.6" fill="#60a5fa"/>
      <rect class="it2" x="11" y="9.2" width="1.8" height="2" fill="#f4efe4"/>
      <rect class="it3" x="14.2" y="9.5" width="1.6" height="1.4" fill="#f472b6"/>
    </g>
    <rect x="4.6" y="11.6" width="14.8" height="4.8" fill="#8b5a2b"/>
    <rect x="4.6" y="11.6" width="14.8" height=".5" fill="#a66d38"/>
    <rect x="8.2" y="11.6" width=".7" height="4.8" fill="#5e3b1a"/>
    <rect x="15.1" y="11.6" width=".7" height="4.8" fill="#5e3b1a"/>
    <rect x="11.4" y="13.4" width="1.2" height=".9" fill="#d4a017"/>
    <g id="lid"><rect x="4.4" y="10.8" width="15.2" height="1" fill="#6f4520"/></g>
  </g>
  <g id="sweat" class="prop">
    <rect x="17.8" y="6.2" width=".7" height=".9" fill="#7dd3fc"/>
    <rect x="17.95" y="5.7" width=".4" height=".5" fill="#7dd3fc"/>
  </g>
  <g id="headphones" class="prop">
    <rect x="6.6" y="4.4" width="10.8" height=".8" fill="#2c2c31"/>
    <rect x="5.8" y="4.9" width=".9" height="2.4" fill="#2c2c31"/>
    <rect x="17.3" y="4.9" width=".9" height="2.4" fill="#2c2c31"/>
    <rect x="4.9" y="6.8" width="1.7" height="2.8" fill="#1d1d1f"/>
    <rect x="17.4" y="6.8" width="1.7" height="2.8" fill="#1d1d1f"/>
    <rect x="5.2" y="7.3" width=".5" height="1.8" fill="#1ed760"/>
    <rect x="18.3" y="7.3" width=".5" height="1.8" fill="#1ed760"/>
  </g>
  <g id="notes" class="prop" fill="#1ed760" font-family="-apple-system, sans-serif" font-weight="700">
    <text class="n1" x="19.6" y="4.6" font-size="3">♪</text>
    <text class="n2" x="2.2" y="5.4" font-size="2.6">♫</text>
    <text class="n3" x="20.6" y="8.2" font-size="2.2">♪</text>
  </g>
  <g id="sparkles" class="prop" fill="#fde68a">
    <g class="s1"><rect x="3.6" y="2.6" width=".5" height="1.7"/><rect x="3" y="3.2" width="1.7" height=".5"/></g>
    <g class="s2"><rect x="19.8" y="1.4" width=".5" height="1.7"/><rect x="19.2" y="2" width="1.7" height=".5"/></g>
    <g class="s3"><rect x="21.6" y="8.4" width=".4" height="1.3"/><rect x="21.15" y="8.85" width="1.3" height=".4"/></g>
  </g>
</svg>`;

const root = document.getElementById("app")!;
root.innerHTML = `<div id="pet">${SPRITE}</div>`;
const petEl = document.getElementById("pet")!;

let snap: Snapshot = { sessions: [], pending: [] };
let pos = { x: 0, y: 0 };
/**
 * Humor forçado pelo próprio mascote (arrasto, arremesso, cenas de teste).
 * Tem prioridade sobre o humor que vem do Claude.
 */
let physical: "" | "held" | "fly" | "think" | "alert" | "dazed" = "";
/** Até quando o mascote fica curtindo a música que acabou de começar. */
let musicUntil = 0;
const MUSIC_MS = 6500;
/** Uma cena (ex.: o atropelamento) está rodando: ignora cliques e arrastos. */
let scene = false;
/** Chamado uma vez quando o mascote pousa depois de um arremesso. */
let afterLand: (() => void) | null = null;

function applyMood() {
  const mood = moodOf(snap);
  // Pedido de permissão vence a música; o resto espera ela acabar.
  const music = mood !== "alert" && Date.now() < musicUntil;
  petEl.dataset.mood = physical || (music ? "music" : mood);
}

// ---------------- posição ----------------

function move(x: number, y: number) {
  pos = { x, y };
  invoke("move_pet", { x, y });
}

function save() {
  localStorage.setItem("pet-pos", JSON.stringify(pos));
}

type Rect = { x: number; y: number; w: number; h: number };

function limits(b: Rect) {
  return {
    minX: b.x - EDGE.left,
    maxX: b.x + b.w - PET_W + EDGE.right,
    minY: b.y - EDGE.top,
    maxY: b.y + b.h - PET_H + EDGE.bottom,
  };
}

async function boundsHere(): Promise<Rect> {
  return invoke<Rect>("screen_bounds", { x: pos.x + PET_W / 2, y: pos.y + PET_H / 2 });
}

async function restore() {
  const saved = localStorage.getItem("pet-pos");
  if (saved) {
    pos = JSON.parse(saved);
  } else {
    const [x, y] = await invoke<[number, number]>("pet_default_position");
    pos = { x, y };
  }
  // Se o monitor onde ele estava sumiu, traz para dentro da tela atual.
  const l = limits(await boundsHere());
  move(Math.min(Math.max(pos.x, l.minX), l.maxX), Math.min(Math.max(pos.y, l.minY), l.maxY));
  invoke("show_pet");
}

// ---------------- arrastar e arremessar ----------------

let press: { sx: number; sy: number; px: number; py: number } | null = null;
let dragging = false;
let samples: { x: number; y: number; t: number }[] = [];
let flight = 0;
let tilt = 0;
let spin = 0;

function setTransform(rotate: number, origin = "50% 0%") {
  petEl.style.transformOrigin = origin;
  petEl.style.transform = `rotate(${rotate}deg)`;
}

petEl.addEventListener("pointerdown", (e) => {
  if (e.button !== 0 || scene) return;
  cancelAnimationFrame(flight);
  petEl.setPointerCapture(e.pointerId);
  press = { sx: e.screenX, sy: e.screenY, px: pos.x, py: pos.y };
  samples = [{ x: e.screenX, y: e.screenY, t: performance.now() }];
  dragging = false;
});

petEl.addEventListener("pointermove", (e) => {
  if (!press) return;
  const dx = e.screenX - press.sx;
  const dy = e.screenY - press.sy;
  if (!dragging && Math.hypot(dx, dy) < DRAG_THRESHOLD) return;
  if (!dragging) {
    dragging = true;
    physical = "held";
    applyMood();
    invoke("set_moving", { moving: true });
  }
  const now = performance.now();
  samples.push({ x: e.screenX, y: e.screenY, t: now });
  samples = samples.filter((s) => now - s.t < 90);
  // Fica pendurado, balançando para o lado em que está sendo puxado.
  const first = samples[0];
  const vx = first && now > first.t ? ((e.screenX - first.x) / (now - first.t)) * 1000 : 0;
  tilt = tilt * 0.7 + Math.max(-28, Math.min(28, -vx * 0.02)) * 0.3;
  petEl.style.transition = "none";
  setTransform(tilt);
  move(press.px + dx, press.py + dy);
});

petEl.addEventListener("pointerup", (e) => {
  if (!press) return;
  press = null;
  if (!dragging) {
    // Foi só um clique: abre (ou fecha) a lista de sessões na nuvem.
    petEl.classList.remove("poke");
    void petEl.offsetWidth;
    petEl.classList.add("poke");
    emit("toggle-sessions");
    return;
  }
  dragging = false;
  const now = performance.now();
  const recent = samples.filter((s) => now - s.t < 90);
  let vx = 0;
  let vy = 0;
  if (recent.length >= 2) {
    const a = recent[0];
    const dt = (now - a.t) / 1000;
    if (dt > 0.01) {
      vx = (e.screenX - a.x) / dt;
      vy = (e.screenY - a.y) / dt;
    }
  }
  const speed = Math.hypot(vx, vy);
  if (speed > MAX_SPEED) {
    vx = (vx / speed) * MAX_SPEED;
    vy = (vy / speed) * MAX_SPEED;
  }
  if (speed < MIN_THROW) land();
  else throwPet(vx, vy);
});

petEl.addEventListener("pointercancel", () => {
  press = null;
  if (dragging) {
    dragging = false;
    land();
  }
});

async function throwPet(vx: number, vy: number) {
  physical = "fly";
  applyMood();
  const l = limits(await boundsHere());
  let x = pos.x;
  let y = pos.y;
  let last = performance.now();
  spin = tilt;

  const step = (now: number) => {
    const dt = Math.min(0.033, (now - last) / 1000);
    last = now;
    const decay = Math.exp(-FRICTION * dt);
    vx *= decay;
    vy *= decay;
    x += vx * dt;
    y += vy * dt;

    let hit = "";
    if (x < l.minX) { x = l.minX; vx = Math.abs(vx) * BOUNCE; hit = "x"; }
    if (x > l.maxX) { x = l.maxX; vx = -Math.abs(vx) * BOUNCE; hit = "x"; }
    if (y < l.minY) { y = l.minY; vy = Math.abs(vy) * BOUNCE; hit = "y"; }
    if (y > l.maxY) { y = l.maxY; vy = -Math.abs(vy) * BOUNCE; hit = "y"; }
    if (hit) squash(hit);

    // Gira conforme a velocidade horizontal.
    spin += vx * dt * 0.25;
    setTransform(spin, "50% 60%");
    move(x, y);

    if (Math.hypot(vx, vy) < 40) land();
    else flight = requestAnimationFrame(step);
  };
  flight = requestAnimationFrame(step);
}

function squash(axis: string) {
  petEl.classList.remove("squash-x", "squash-y");
  void petEl.offsetWidth;
  petEl.classList.add(`squash-${axis}`);
}

function land() {
  physical = "";
  // Volta em pé, girando pelo caminho mais curto.
  const upright = Math.round(spin / 360) * 360;
  petEl.style.transition = "transform .35s cubic-bezier(.3,1.6,.5,1)";
  setTransform(dragging ? tilt : upright, "50% 60%");
  setTimeout(() => {
    petEl.style.transition = "none";
    spin = 0;
    tilt = 0;
    setTransform(0);
  }, 380);
  applyMood();
  save();
  invoke("set_moving", { moving: false });
  const next = afterLand;
  afterLand = null;
  next?.();
}

// ---------------- cena de teste: atropelado por um caminhão ----------------

const TRUCK_SPEED = 450; // px/s
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

async function truckScene() {
  if (scene) return;
  scene = true;
  cancelAnimationFrame(flight);
  try {
    const b = await boundsHere();
    const local = pos.x - b.x;
    // O caminhão vem do lado com mais estrada, para dar tempo de vê-lo.
    const dir: 1 | -1 = local >= b.w - (local + PET_W) ? 1 : -1;
    const impactX = dir === 1 ? local + EDGE.left : local + PET_W - EDGE.right;
    const travel = dir === 1 ? impactX : b.w - impactX;
    const impactMs = (travel / TRUCK_SPEED) * 1000;

    // 1. Pensando na vida...
    physical = "think";
    applyMood();
    await sleep(2200);

    // 2. ...lá vem o caminhão.
    await invoke("truck_show", { x: b.x, y: pos.y, w: b.w, h: PET_H });
    await emitTo("truck", "truck-run", { dir, width: b.w, impactX, speed: TRUCK_SPEED });
    // Se a janela do caminhão travar, a faixa não pode ficar na tela para sempre.
    const runMs = ((b.w + 400) / TRUCK_SPEED) * 1000;
    setTimeout(() => invoke("truck_hide"), runMs + 3000);
    await sleep(Math.max(0, impactMs - 380));
    physical = "alert"; // percebe tarde demais
    applyMood();
    await sleep(Math.min(380, impactMs));

    // 3. Pancada: achata e sai voando girando.
    squash("x");
    tilt = 0;
    afterLand = dazed;
    invoke("set_moving", { moving: true });
    throwPet(dir * 2800, -650);
  } catch (err) {
    console.error(err);
    scene = false;
    physical = "";
    applyMood();
  }
}

/** 4. Caído e atordoado, com estrelinhas; depois se recompõe. */
async function dazed() {
  physical = "dazed";
  applyMood();
  await sleep(4800);
  petEl.classList.remove("shake");
  void petEl.offsetWidth;
  petEl.classList.add("shake");
  await sleep(600);
  petEl.classList.remove("shake");
  physical = "";
  scene = false;
  applyMood();
}

// ---------------- estado do Claude ----------------

subscribe((s) => {
  snap = s;
  applyMood();
});

listen("attention", () => {
  petEl.classList.remove("jump");
  void petEl.offsetWidth;
  petEl.classList.add("jump");
});

listen<[number, number]>("pet-recall", (e) => {
  cancelAnimationFrame(flight);
  const [x, y] = e.payload;
  move(x, y);
  save();
});

listen("demo-truck", () => truckScene());

// Música nova no Spotify: põe os fones e dança um pouco.
listen("spotify-track", () => {
  if (scene || physical === "held" || physical === "fly") return;
  musicUntil = Date.now() + MUSIC_MS;
  petEl.classList.remove("jump");
  void petEl.offsetWidth;
  petEl.classList.add("jump");
  applyMood();
  setTimeout(applyMood, MUSIC_MS + 50);
});

// O humor "feliz" e o "cochilo" dependem do relógio.
setInterval(applyMood, 2000);

restore();

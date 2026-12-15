import "./truck.css";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

// Janela "truck": uma faixa transparente da largura da tela, na altura do
// mascote, por onde o caminhão passa. Não recebe cliques (ver truck_show).

export type TruckRun = {
  /** 1 = vai para a direita, -1 = vai para a esquerda. */
  dir: 1 | -1;
  /** Largura da faixa (px). */
  width: number;
  /** Onde a frente do caminhão encontra o mascote (px, dentro da faixa). */
  impactX: number;
  /** px/s */
  speed: number;
};

const TRUCK_W = 160;
const DARK = "#1d1d1f";
// Cores da logo Lincros (marinho do letreiro, amarelo, ciano e roxo das fitas do símbolo).
const NAVY = "#282648";
const YELLOW = "#f0c716";
const CYAN = "#66b5dc";
const PURPLE = "#250585";
// Símbolo oficial (assets do manual de marca), só recortado e reduzido.
const SIMBOLO = new URL("./assets/lincros-simbolo.png", import.meta.url).href;

// Carrega a fonte da marca antes da primeira corrida, para o "TMS" não piscar.
document.fonts.load('10px "Lincros"');

function wheel(cx: number) {
  return `<g class="wheel">
    <circle cx="${cx}" cy="16" r="2.6" fill="${DARK}"/>
    <circle cx="${cx}" cy="16" r="1.2" fill="#9aa0a8"/>
    <rect class="spoke" x="${cx - 0.2}" y="14.8" width=".4" height="2.4" fill="#55555d"/>
  </g>`;
}

// Pixel-art em unidades de 4px, virado para a direita (frente em x≈40).
const SVG = `
<svg id="truck-svg" viewBox="-7 0 47 20" width="${TRUCK_W + 28}" height="80" shape-rendering="crispEdges">
  <g id="speed" fill="#ffffff">
    <rect class="sl1" x="-7" y="4" width="5" height=".5"/>
    <rect class="sl2" x="-6" y="8" width="5" height=".5"/>
    <rect class="sl3" x="-7" y="12" width="5" height=".5"/>
  </g>
  <g id="smoke" fill="#b9b9c0">
    <circle class="p1" cx="26.7" cy="0.6" r=".9"/>
    <circle class="p2" cx="26.7" cy="0.6" r=".7"/>
  </g>
  <g id="chassis">
    <rect x="26.3" y="0.8" width=".8" height="4" fill="#9e9da8"/>
    <!-- baú -->
    <rect x="0" y="1" width="26" height="13" fill="${NAVY}"/>
    <rect x="0" y="1" width="26" height=".5" fill="#3a3862"/>
    <rect x=".6" y="2" width=".4" height="10" fill="#1d1b42"/>
    <text class="no-flip" x="13" y="8.1" text-anchor="middle" font-family="Lincros, ui-rounded, sans-serif"
      font-size="6.6" letter-spacing=".4" fill="#ffffff">TMS</text>
    <rect x="0" y="9.6" width="26" height=".8" fill="${YELLOW}"/>
    <rect x="0" y="10.7" width="26" height=".8" fill="${CYAN}"/>
    <rect x="0" y="12.6" width="26" height="1.4" fill="#1d1b42"/>
    <rect x="26" y="10" width="1" height="4" fill="#55555d"/>
    <!-- cabine -->
    <rect x="27" y="3" width="8" height="1" fill="${PURPLE}"/>
    <rect x="27" y="4" width="10" height="10" fill="#f4f4f6"/>
    <rect x="37" y="8" width="2.6" height="6" fill="#dddde2"/>
    <rect x="27" y="12.8" width="12.6" height=".7" fill="${PURPLE}"/>
    <rect x="33" y="5" width="3.6" height="3.6" fill="#bfe3ff"/>
    <rect x="34" y="5.5" width=".6" height="2" fill="#ffffff" opacity=".75"/>
    <rect x="28.5" y="5" width="3.5" height="3" fill="#bfe3ff"/>
    <rect x="29.6" y="6.2" width="1.5" height="1.8" fill="${DARK}" opacity=".55"/>
    <rect x="32.5" y="4.5" width=".3" height="8.3" fill="#b5b6b4"/>
    <image class="no-flip logo" href="${SIMBOLO}" x="28.1" y="8.6" width="3.8" height="3.8"/>
    <rect x="31.95" y="9.2" width=".45" height=".4" fill="#9e9da8"/>
    <rect class="headlight" x="38.9" y="8.6" width=".9" height="1.3" fill="#fff6b0"/>
    <rect x="38" y="10.6" width="1.6" height=".3" fill="${NAVY}"/>
    <rect x="38" y="11.4" width="1.6" height=".3" fill="${NAVY}"/>
    <rect x="36.4" y="13.3" width="3.9" height="1.2" fill="#b5b6b4"/>
    <rect x="1" y="14" width="36" height="1.3" fill="#2b2b2f"/>
  </g>
  ${wheel(5)}${wheel(10.5)}${wheel(32)}
</svg>`;

const BAM = `
<svg viewBox="0 0 30 24" width="96" height="77">
  <polygon fill="#fde047" stroke="#1d1d1f" stroke-width=".8" stroke-linejoin="round"
    points="15,0 18,7 25,3 22,10 30,12 22,14 26,21 18,17 15,24 12,17 4,21 8,14 0,12 8,10 5,3 12,7"/>
  <text x="15" y="14.2" text-anchor="middle" font-family="ui-rounded, 'Arial Black', sans-serif"
    font-weight="900" font-size="6" fill="#dc2626" stroke="#1d1d1f" stroke-width=".25">BAM!</text>
</svg>`;

const root = document.getElementById("app")!;
root.innerHTML = `<div id="truck">${SVG}</div><div id="bam">${BAM}</div>`;
const truck = document.getElementById("truck")!;
const bam = document.getElementById("bam")!;

let frame = 0;
let timer = 0;
let watchdog = 0;
/** Fora da faixa: o caminhão nunca fica parado à vista. */
const OFF = "translateX(-100000px)";

function boom(x: number) {
  bam.style.left = `${x - 48}px`;
  bam.classList.remove("pop");
  void bam.offsetWidth;
  bam.classList.add("pop");
}

function stop() {
  cancelAnimationFrame(frame);
  clearTimeout(timer);
  clearTimeout(watchdog);
}

function finish() {
  stop();
  truck.style.transform = OFF;
  invoke("truck_hide");
}

function run({ dir, width, impactX, speed }: TruckRun) {
  stop();
  bam.classList.remove("pop");
  truck.classList.toggle("left", dir === -1);
  // `front` é a ponta do para-choque; o caminhão nasce fora da tela.
  const start = dir === 1 ? 0 : width;
  const end = dir === 1 ? width + TRUCK_W + 40 : -TRUCK_W - 40;
  const totalMs = (Math.abs(end - start) / speed) * 1000;
  const t0 = performance.now();
  let hit = false;

  // A posição sai do relógio, não da contagem de quadros. Assim, se a janela
  // ficar sem requestAnimationFrame (o macOS às vezes pausa a de uma janela que
  // acabou de aparecer), o setTimeout continua movendo o caminhão até o fim.
  const tick = () => {
    const front = start + dir * speed * ((performance.now() - t0) / 1000);
    // O SVG tem 28px de linhas de velocidade antes da traseira.
    truck.style.transform = `translateX(${dir === 1 ? front - TRUCK_W - 28 : front}px)`;
    if (!hit && (dir === 1 ? front >= impactX : front <= impactX)) {
      hit = true;
      boom(impactX);
    }
    if (dir === 1 ? front >= end : front <= end) {
      finish();
      return false;
    }
    return true;
  };
  const onFrame = () => {
    if (tick()) frame = requestAnimationFrame(onFrame);
  };
  const onTimer = () => {
    if (tick()) timer = window.setTimeout(onTimer, 40);
  };
  tick();
  frame = requestAnimationFrame(onFrame);
  timer = window.setTimeout(onTimer, 40);
  // Última garantia: some com a faixa mesmo que nada acima rode.
  watchdog = window.setTimeout(finish, totalMs + 1500);
}

listen<TruckRun>("truck-run", (e) => run(e.payload));

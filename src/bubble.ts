import "./bubble.css";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  CONTEXT_WARN, contextUsage, decide, duration, esc, stalledFor, focusSession, formatTokens, sessionTitle, sessionTitleParts, subscribe,
  type Activity, type NowPlaying, type Session, type Snapshot,
} from "./shared";

/** Quanto tempo a nuvem de "pronto" fica na tela. */
const DONE_MS = 12_000;
/** Quanto tempo o cartão "Tocando agora" fica na tela. */
const MUSIC_MS = 9_000;
/** Linhas do histórico enquanto trabalha: as últimas ações + a atual. */
const HISTORY = 3;
const SHADOW = 8; // espaço para a sombra em volta da nuvem
const TAIL = 10; // altura do rabinho

const root = document.getElementById("app")!;
root.innerHTML = `<div id="wrap"><div id="bubble"></div><div id="tail"></div></div>`;
const wrap = document.getElementById("wrap")!;
const bubble = document.getElementById("bubble")!;

let snap: Snapshot = { sessions: [], pending: [] };
let lastHtml = "";
let lastSize = "";
/** Mensagem que o usuário dispensou no ×; volta a aparecer quando algo mudar. */
let dismissed = "";
let currentKey = "";

/** Aviso curto do próprio app (ex.: atualização disponível). */
let notice: { text: string; until: number } | null = null;
const NOTICE_MS = 10_000;

/** Música que acabou de começar no Spotify, com a capa quando chegar. */
let music: (NowPlaying & { until: number }) | null = null;

const CLOSE = `<button class="close" data-close title="Dispensar">×</button>`;

/** Pedido de permissão escolhido nas setas (null: o mais antigo). */
let pendingPick: string | null = null;

/** Lista de sessões aberta pelo clique no mascote; fecha sozinha sem uso. */
let listUntil = 0;
const LIST_MS = 20_000;

const STATUS_LABEL: Record<Session["status"], string> = {
  working: "trabalhando",
  permission: "pedindo permissão",
  waiting: "esperando você",
  idle: "pronto",
};

/** Devolve a chave da mensagem (para o ×) e o HTML. */
function content(): [string, string] {
  const p = snap.pending.find((x) => x.id === pendingPick) ?? snap.pending[0];
  if (p) {
    return [p.id, permissionHtml(p)];
  }
  if (Date.now() < listUntil) {
    return ["list", listHtml()];
  }
  if (notice && Date.now() < notice.until) {
    return [`notice:${notice.text}`, `<div class="head"><b>Claudinho</b>${CLOSE}</div><div class="line">${esc(notice.text)}</div>`];
  }
  if (music && Date.now() < music.until) {
    return [`music:${music.id}`, musicHtml(music)];
  }
  const s = focusSession(snap);
  if (!s) return ["", ""];
  const key = `${s.id}:${s.status}:${s.question?.question ?? ""}:${s.current?.at ?? ""}:${s.recent[0]?.at ?? ""}:${s.finished_at ?? ""}:${s.compacting}:${stalledFor(s) != null}`;
  return [key, sessionHtml(s)];
}

/** Lista compacta: uma linha por sessão; clicar fixa o foco nela. */
function listHtml(): string {
  const focus = focusSession(snap);
  const rows = snap.sessions.map((s) => {
    const pinned = s.id === snap.focus;
    const quiet = stalledFor(s);
    const time = quiet != null
      ? ` · <span class="stalled">parada há ${duration(quiet)}?</span>`
      : s.status === "working" && s.turn_at ? ` · ${duration(Date.now() - s.turn_at)}` : "";
    const cls = ["row", s.id === focus?.id ? "focused" : "", pinned ? "pinned" : ""].join(" ");
    return `
      <button class="${cls}" data-focus="${esc(s.id)}" title="${pinned ? "Fixada: clique para voltar ao automático" : "Acompanhar esta sessão"}">
        <span class="dot ${s.status}"></span>
        <span class="row-title">${title(s)}</span>
        ${contextChip(s)}
        <span class="row-status">${STATUS_LABEL[s.status]}${time}</span>
        ${pinned ? `<span class="pin" title="Fixada">📌</span>` : ""}
      </button>`;
  });
  const body = rows.length ? rows.join("") : `<div class="line">Nenhuma sessão do Claude Code aberta.</div>`;
  const auto = snap.focus ? `<button class="link" data-focus="">Seguir automático</button>` : "";
  return `
    <div class="head"><b>Sessões</b> <span class="count">${snap.sessions.length}</span>${CLOSE}</div>
    <div class="rows">${body}</div>
    <div class="list-actions">${auto}<button class="link" data-details>Abrir detalhes</button></div>`;
}

function permissionHtml(p: Snapshot["pending"][number]): string {
    // Vários pedidos ao mesmo tempo (abas diferentes): "1 de 2" com setas.
    const total = snap.pending.length;
    const pos = snap.pending.indexOf(p) + 1;
    const more = total > 1
      ? `<span class="queue"><button class="nav" data-nav="-1" title="Pedido anterior"${pos === 1 ? " disabled" : ""}>‹</button>${pos} de ${total}<button class="nav" data-nav="1" title="Próximo pedido"${pos === total ? " disabled" : ""}>›</button></span>`
      : "";
    const sess = snap.sessions.find((s) => s.id === p.session_id);
    const lines = p.detail.split("\n");
    const code = lines.slice(0, 6).join("\n") + (lines.length > 6 ? "\n…" : "");
    return `
      <div class="head">${title(sess ?? { worktree: null, branch: null, project: p.project, cwd: "" })} · ${esc(p.tool)} ${more}</div>
      <div class="title">Posso ${esc(lowerFirst(p.title))}?</div>
      <pre>${esc(code)}</pre>
      ${alwaysHint(p)}
      <div class="actions">
        <button class="ghost" data-id="${p.id}" data-decision="terminal" title="Responder no terminal">Terminal</button>
        <button class="deny" data-id="${p.id}" data-decision="deny">Negar</button>
        ${p.can_always ? `<button class="always" data-id="${p.id}" data-decision="always" title="${esc(alwaysTip(p))}">Sempre</button>` : ""}
        <button class="approve" data-id="${p.id}" data-decision="allow">Aprovar</button>
      </div>`;
}

/** Linha que diz o que o botão "Sempre" libera. */
function alwaysHint(p: Snapshot["pending"][number]): string {
  if (!p.always_label) return "";
  const where = p.always_label.endsWith("nesta sessão") ? "" : " neste projeto";
  return `<div class="always-hint"><b>Sempre</b> libera <code>${esc(p.always_label)}</code>${where}</div>`;
}

function alwaysTip(p: Snapshot["pending"][number]): string {
  if (!p.always_label) return "Aprovar e não perguntar de novo";
  return p.always_label.endsWith("nesta sessão")
    ? `Aprovar e ${p.always_label}`
    : `Aprovar e não perguntar de novo: grava ${p.always_label} em .claude/settings.local.json do projeto`;
}

/** Título da nuvem: worktree, senão branch, senão pasta. A dica mostra o resto. */
function title(s: Pick<Session, "worktree" | "branch" | "project" | "cwd">): string {
  const part = sessionTitleParts(s);
  const icon = part.kind === "worktree" ? `<span class="wt-icon">⧉</span>` : part.kind === "branch" ? `<span class="branch-icon">⎇</span>` : "";
  const tip = [s.cwd || s.project, s.worktree && s.branch ? `branch ${s.branch}` : ""].filter(Boolean).join("\n");
  return `<b title="${esc(tip)}">${icon}${esc(sessionTitle(s))}</b>`;
}

/** Indicador de contexto no título: "152k" ou "152k · 74%", colorido perto do limite. */
function contextChip(s: Session): string {
  const u = contextUsage(s);
  if (!u) return "";
  if (u.pct == null) {
    return `<span class="ctx" title="Tokens na conversa. O percentual aparece depois da primeira compactação automática da sessão.">${formatTokens(u.tokens)}</span>`;
  }
  const pct = Math.round(u.pct * 100);
  const level = u.pct >= CONTEXT_WARN ? "high" : u.pct >= 0.75 ? "warn" : "ok";
  const title = `${u.tokens.toLocaleString("pt-BR")} tokens; a compactação automática desta sessão dispara perto de ${s.compact_at!.toLocaleString("pt-BR")}.`;
  return `<span class="ctx ${level}" title="${esc(title)}">${formatTokens(u.tokens)} · ${pct}%</span>`;
}

/** Aviso discreto quando a sessão "trabalhando" está quieta demais. */
function stallWarning(s: Session): string {
  const quiet = stalledFor(s);
  if (quiet == null) return "";
  const text = s.current
    ? `${esc(s.current.tool)} rodando há ${duration(Date.now() - s.current.at)} sem novidades. Pode ser um comando travado ou só demorado.`
    : `Sem nenhum sinal do Claude há ${duration(quiet)}. Vale olhar o terminal.`;
  return `<div class="line stall" title="Nenhum evento do Claude Code nesta sessão desde ${new Date(s.updated_at).toLocaleTimeString("pt-BR")}">⏳ ${text}</div>`;
}

/** Aviso abaixo do histórico quando a compactação está perto. */
function contextWarning(s: Session): string {
  const u = contextUsage(s);
  if (!u || u.pct == null || u.pct < CONTEXT_WARN || s.compacting) return "";
  return `<div class="line ctx-warning">Contexto em ${Math.round(u.pct * 100)}%: a compactação automática deve acontecer em breve.</div>`;
}

/** Pergunta do Claude: só informa; a resposta é no terminal. */
function questionHtml(s: Session, q: NonNullable<Session["question"]>): string {
  const tag = q.header ? `<span class="tool">${esc(q.header)}</span>` : "";
  const options = q.options
    .map((o, i) => `<li><span class="num">${i + 1}</span><span><b>${esc(o.label)}</b>${o.description ? `<small>${esc(truncate(o.description, 90))}</small>` : ""}</span></li>`)
    .join("");
  const notes = [
    "Responda no terminal",
    q.multi_select ? "pode escolher mais de uma" : "",
    q.total > 1 ? `pergunta 1 de ${q.total}` : "",
  ].filter(Boolean).join(" · ");
  return `
    <div class="head">${title(s)} · pergunta pra você${CLOSE}</div>
    <div class="line">${tag}<span class="title">${esc(q.question)}</span></div>
    ${options ? `<ol class="options">${options}</ol>` : ""}
    <div class="hint">${notes}</div>`;
}

function activityLine(a: Activity, cls: string): string {
  const mark = cls.startsWith("past") && !a.ok ? `<span class="fail" title="falhou">✗</span>` : "";
  return `<div class="line ${cls}"><span class="tool">${esc(a.tool)}</span>${mark}<span class="label">${esc(a.label)}</span></div>`;
}

/**
 * Histórico curto do turno: as últimas ações (mais antiga em cima) e, por
 * último, o que está acontecendo agora. Uma ação rápida não some quando o
 * Claude volta a pensar.
 */
function historyHtml(s: Session): string {
  const turn = s.turn_at ?? 0;
  const past = s.recent
    .filter((a) => a.at >= turn)
    .slice(0, HISTORY - 1)
    .reverse()
    .map((a, i, arr) => activityLine(a, i === arr.length - 1 ? "past recent" : "past"));
  const now = s.current
    ? activityLine(s.current, "now")
    : `<div class="line now thinking"><span class="label">Pensando…</span></div>`;
  return past.join("") + now;
}

function sessionHtml(s: Session): string {
  if (s.compacting) {
    return `
      <div class="head">${title(s)}${contextChip(s)}${CLOSE}</div>
      <div class="line now"><span class="tool">Compactar</span><span>Arrumando as malas: resumindo a conversa para liberar espaço…</span></div>`;
  }
  if (s.status === "working") {
    const others = snap.sessions.filter((o) => o.status === "working").length - 1;
    return `
      <div class="head">${title(s)}${contextChip(s)}${others > 0 ? ` <span class="count">+${others}</span>` : ""}${CLOSE}</div>
      <div class="history">${historyHtml(s)}</div>${stallWarning(s)}${contextWarning(s)}`;
  }
  if (s.status === "waiting" && s.question) {
    return questionHtml(s, s.question);
  }
  if (s.status === "waiting") {
    return `<div class="head">${title(s)}${CLOSE}</div><div class="line">Tem uma pergunta pra você no terminal.</div>`;
  }
  if (s.finished_at && Date.now() - s.finished_at < DONE_MS) {
    const n = s.tools_in_turn;
    const msg = s.last_message ? esc(truncate(s.last_message, 160)) : "Terminei!";
    return `
      <div class="head">${title(s)}${contextChip(s)} · pronto${n ? ` em ${n} aç${n > 1 ? "ões" : "ão"}` : ""}${CLOSE}</div>
      <div class="line done">${msg}</div>`;
  }
  return "";
}

function musicHtml(m: NonNullable<typeof music>): string {
  const cover = m.cover
    ? `<img class="cover" src="${esc(m.cover)}" alt="">`
    : `<div class="cover none">♪</div>`;
  return `
    <div class="music">
      ${cover}
      <div class="meta">
        <div class="head"><span class="spotify-dot"></span>Tocando agora${CLOSE}</div>
        <div class="song">${esc(m.name || "Sem título")}</div>
        ${m.artist ? `<div class="artist">${esc(m.artist)}</div>` : ""}
        ${m.album ? `<div class="album">${esc(m.album)}</div>` : ""}
      </div>
    </div>`;
}

/** Capa pelo oEmbed público do Spotify (sem login). */
async function fetchCover(url: string): Promise<string | null> {
  try {
    const r = await fetch(`https://open.spotify.com/oembed?url=${encodeURIComponent(url)}`);
    if (!r.ok) return null;
    const data = await r.json();
    return typeof data.thumbnail_url === "string" ? data.thumbnail_url : null;
  } catch {
    return null;
  }
}

function lowerFirst(t: string) {
  return t ? t[0].toLowerCase() + t.slice(1) : t;
}

function truncate(t: string, n: number) {
  return t.length > n ? t.slice(0, n).trimEnd() + "…" : t;
}

function render() {
  const [key, full] = content();
  currentKey = key;
  const html = key && key === dismissed ? "" : full;
  if (html !== lastHtml) {
    bubble.innerHTML = html;
    lastHtml = html;
  }
  const visible = html !== "";
  const r = bubble.getBoundingClientRect();
  const w = Math.ceil(r.width) + SHADOW * 2;
  const h = Math.ceil(r.height) + TAIL + SHADOW * 2;
  const sizeKey = `${w}x${h}:${visible}`;
  if (sizeKey !== lastSize) {
    lastSize = sizeKey;
    invoke("set_bubble", { width: w, height: h, visible });
  }
}

// Clique nos botões decide; clique no resto da nuvem abre os detalhes.
wrap.addEventListener("click", (e) => {
  const target = e.target as HTMLElement;
  if (target.closest("[data-close]")) {
    if (currentKey === "list") listUntil = 0;
    else dismissed = currentKey;
    render();
    return;
  }
  const nav = target.closest("button[data-nav]") as HTMLButtonElement | null;
  if (nav) {
    const cur = snap.pending.findIndex((x) => x.id === currentKey);
    const next = snap.pending[cur + Number(nav.dataset.nav)];
    if (next) pendingPick = next.id;
    render();
    return;
  }
  const row = target.closest("[data-focus]") as HTMLElement | null;
  if (row) {
    const id = row.dataset.focus || null;
    // Clicar na sessão já fixada solta o foco.
    invoke("set_focus", { id: id === snap.focus ? null : id });
    listUntil = 0;
    dismissed = "";
    render();
    return;
  }
  if (target.closest("[data-details]")) {
    listUntil = 0;
    render();
    invoke("open_details");
    return;
  }
  if (currentKey === "list") {
    listUntil = Date.now() + LIST_MS; // mexendo na lista: mantém aberta
    return;
  }
  const btn = (e.target as HTMLElement).closest("button[data-decision]") as HTMLButtonElement | null;
  if (btn) {
    btn.disabled = true;
    decide(btn.dataset.id!, btn.dataset.decision!);
    return;
  }
  if ((e.target as HTMLElement).closest("pre")) return; // deixa selecionar o comando
  invoke("open_details");
});

listen("toggle-sessions", () => {
  listUntil = Date.now() < listUntil ? 0 : Date.now() + LIST_MS;
  render();
});

window.addEventListener("keydown", (e) => {
  if (e.key === "Escape" && Date.now() < listUntil) {
    listUntil = 0;
    render();
  }
});

listen<string>("app-notice", (e) => {
  notice = { text: e.payload, until: Date.now() + NOTICE_MS };
  render();
});

listen<NowPlaying>("spotify-track", async (e) => {
  const track = e.payload;
  music = { ...track, until: Date.now() + MUSIC_MS };
  render();
  if (track.cover || !track.url) return;
  const cover = await fetchCover(track.url);
  if (cover && music?.id === track.id) {
    music.cover = cover;
    lastHtml = ""; // força redesenhar com a capa
    render();
  }
});

// A capa muda o tamanho da nuvem quando termina de carregar.
bubble.addEventListener("load", () => render(), true);

listen<{ side: "above" | "below"; tail: number }>("bubble-layout", (e) => {
  wrap.dataset.side = e.payload.side;
  wrap.style.setProperty("--tail-x", `${e.payload.tail - SHADOW}px`);
});

subscribe((s) => {
  snap = s;
  render();
});
setInterval(render, 1000);

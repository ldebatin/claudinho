import "./details.css";
import { ago, decide, esc, STATUS_TEXT, subscribe, type Activity, type Pending, type Session, type Snapshot } from "./shared";

const root = document.getElementById("app")!;
root.innerHTML = `
  <header>
    <h1>Claudinho</h1>
    <span id="summary"></span>
  </header>
  <main id="list"></main>`;
const list = document.getElementById("list")!;
const summary = document.getElementById("summary")!;

let snap: Snapshot = { sessions: [], pending: [] };
let lastHtml = "";

function pendingCard(p: Pending): string {
  return `
    <section class="card perm">
      <div class="card-head">
        <span class="project">${esc(p.project)}</span>
        <span class="chip permission">${esc(p.tool)}</span>
        <span class="ago">${ago(p.created_at)}</span>
      </div>
      <div class="perm-title">Claude quer: <b>${esc(p.title)}</b></div>
      <pre class="code">${esc(p.detail)}</pre>
      ${p.always_label ? `<div class="always-hint">"Sempre permitir" libera <code>${esc(p.always_label)}</code>${p.always_label.endsWith("nesta sessão") ? "" : " neste projeto (.claude/settings.local.json)"}</div>` : ""}
      <div class="actions">
        <button class="ghost" data-id="${p.id}" data-decision="terminal">Responder no terminal</button>
        <button class="deny" data-id="${p.id}" data-decision="deny">Negar</button>
        ${p.can_always ? `<button class="always" data-id="${p.id}" data-decision="always" title="${esc(p.always_label ?? "")}">Sempre permitir</button>` : ""}
        <button class="approve" data-id="${p.id}" data-decision="allow">Aprovar</button>
      </div>
    </section>`;
}

function activity(a: Activity): string {
  return `
    <li class="${a.ok ? "" : "fail"}">
      <span class="tool">${esc(a.tool)}</span>
      <span class="what">${esc(a.label)}</span>
      <span class="ago">${ago(a.at)}</span>
    </li>`;
}

function sessionCard(s: Session): string {
  const now = s.current
    ? `<div class="now"><span class="tool">${esc(s.current.tool)}</span><span class="what">${esc(s.current.label)}</span><span class="spinner"></span></div>`
    : s.status === "working"
      ? `<div class="now"><span class="what muted">Pensando…</span><span class="spinner"></span></div>`
      : "";
  const result = s.last_message && s.status !== "working"
    ? `<div class="result"><div class="label">Resposta final${s.tools_in_turn ? ` · ${s.tools_in_turn} ações` : ""}</div><p>${esc(s.last_message)}</p></div>`
    : "";
  const history = s.recent.length
    ? `<details ${s.status === "working" ? "open" : ""}><summary>Histórico (${s.recent.length})</summary><ul>${s.recent.map(activity).join("")}</ul></details>`
    : "";
  return `
    <section class="card">
      <div class="card-head">
        <span class="project">${esc(s.project)}</span>
        <span class="chip ${s.status}">${STATUS_TEXT[s.status]}</span>
        <span class="ago">${ago(s.updated_at)}</span>
      </div>
      <div class="cwd">${esc(s.cwd)}</div>
      ${s.prompt ? `<div class="prompt">${esc(s.prompt)}</div>` : ""}
      ${now}${result}${history}
    </section>`;
}

function render() {
  const working = snap.sessions.filter((s) => s.status === "working").length;
  summary.textContent = `${snap.sessions.length} sessão(ões) · ${working} trabalhando · ${snap.pending.length} pedido(s)`;
  const html =
    [...snap.pending.map(pendingCard), ...snap.sessions.map(sessionCard)].join("") ||
    `<div class="empty">
       <p>Nenhuma sessão do Claude Code por aqui ainda.</p>
       <p>Abra o <code>claude</code> num terminal. Se nada aparecer, use <b>Instalar hooks no Claude Code</b> no ícone da barra de menus.</p>
     </div>`;
  if (html === lastHtml) return;
  // Preserva quais históricos o usuário abriu/fechou.
  const open = new Set([...list.querySelectorAll("details")].map((d, i) => (d.open ? i : -1)));
  list.innerHTML = html;
  lastHtml = html;
  if (open.size) list.querySelectorAll("details").forEach((d, i) => open.has(i) && (d.open = true));
}

list.addEventListener("click", (e) => {
  const btn = (e.target as HTMLElement).closest("button[data-decision]") as HTMLButtonElement | null;
  if (!btn) return;
  btn.disabled = true;
  decide(btn.dataset.id!, btn.dataset.decision!);
});

subscribe((s) => {
  snap = s;
  render();
});
setInterval(render, 5000);

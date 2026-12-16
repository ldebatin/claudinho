import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export type Activity = { tool: string; label: string; at: number; ok: boolean };
export type Status = "working" | "permission" | "idle" | "waiting";
export type Session = {
  id: string;
  project: string;
  cwd: string;
  /** Raiz do checkout: repositório principal ou worktree. */
  worktree: string | null;
  branch: string | null;
  status: Status;
  prompt: string | null;
  current: Activity | null;
  recent: Activity[];
  tools_in_turn: number;
  turn_at: number | null;
  last_message: string | null;
  updated_at: number;
  finished_at: number | null;
  /** Tokens na conversa (lidos do transcript). */
  context_tokens: number | null;
  /** Onde a última compactação automática da sessão disparou. */
  compact_at: number | null;
  /** O Claude está compactando a conversa agora. */
  compacting: boolean;
  /** Pergunta do Claude aberta no terminal (AskUserQuestion). */
  question: Question | null;
};
export type Question = {
  header: string;
  question: string;
  options: { label: string; description: string }[];
  multi_select: boolean;
  total: number;
};
export type Pending = {
  id: string;
  session_id: string;
  project: string;
  tool: string;
  title: string;
  detail: string;
  description: string | null;
  can_always: boolean;
  /** O que "Sempre" libera, ex.: "Bash(npm test:*)". */
  always_label: string | null;
  created_at: number;
};
export type Snapshot = {
  sessions: Session[];
  pending: Pending[];
  /** Sessão fixada pelo usuário na lista do mascote. */
  focus?: string | null;
};

/** Música que começou a tocar no Spotify (evento "spotify-track"). */
export type NowPlaying = {
  id: string;
  name: string;
  artist: string;
  album: string;
  /** Link da faixa no open.spotify.com, para buscar a capa. */
  url: string | null;
  /** Capa já pronta (Windows: data URL; Linux: link), quando o sistema fornece. */
  cover: string | null;
};

/** Quanto tempo o mascote fica comemorando depois de um turno. */
export const HAPPY_MS = 8_000;

export const STATUS_TEXT: Record<Status, string> = {
  working: "trabalhando",
  permission: "pedindo permissão",
  idle: "pronto",
  waiting: "esperando você",
};

/**
 * Título da sessão, uma coisa ou outra: o nome da worktree (se o Claude está
 * numa worktree), senão a branch, senão o nome da pasta.
 */
export function sessionTitleParts(s: Pick<Session, "worktree" | "branch" | "project">): { kind: "worktree" | "branch" | "folder"; text: string } {
  if (s.worktree) return { kind: "worktree", text: s.worktree };
  if (s.branch) return { kind: "branch", text: s.branch };
  return { kind: "folder", text: s.project };
}

export function sessionTitle(s: Pick<Session, "worktree" | "branch" | "project">): string {
  return sessionTitleParts(s).text;
}

/** A partir de que fração do limite a nuvem avisa que a compactação está perto. */
export const CONTEXT_WARN = 0.9;

/** "152k", "1,2M". */
export function formatTokens(n: number): string {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1).replace(".", ",")}M`;
  if (n >= 1_000) return `${Math.round(n / 1_000)}k`;
  return String(n);
}

/**
 * Uso do contexto. `pct` só existe quando a sessão já mostrou onde a
 * compactação automática dispara (o tamanho da janela varia por sessão).
 */
export function contextUsage(s: Pick<Session, "context_tokens" | "compact_at">) {
  if (s.context_tokens == null) return null;
  const pct = s.compact_at ? Math.min(1, s.context_tokens / s.compact_at) : null;
  return { tokens: s.context_tokens, pct };
}

export function esc(text: string): string {
  return text.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
}

/** Sem eventos por tanto tempo, uma sessão "trabalhando" parece parada. */
export const STALL_THINKING_MS = 5 * 60_000;
/** Com uma ferramenta rodando (build, testes), espera mais antes de avisar. */
export const STALL_TOOL_MS = 10 * 60_000;

/** Há quanto tempo a sessão "trabalhando" está sem eventos, se passou do limite. */
export function stalledFor(s: Session, now = Date.now()): number | null {
  if (s.status !== "working" || s.compacting) return null;
  const quiet = now - s.updated_at;
  return quiet >= (s.current ? STALL_TOOL_MS : STALL_THINKING_MS) ? quiet : null;
}

/** "45s", "3 min", "1 h 12 min". */
export function duration(ms: number): string {
  const s = Math.max(0, Math.round(ms / 1000));
  if (s < 60) return `${s}s`;
  const m = Math.floor(s / 60);
  if (m < 60) return `${m} min`;
  return `${Math.floor(m / 60)} h${m % 60 ? ` ${m % 60} min` : ""}`;
}

export function ago(ts: number): string {
  const s = Math.max(0, Math.round((Date.now() - ts) / 1000));
  if (s < 5) return "agora";
  if (s < 60) return `${s}s`;
  const m = Math.round(s / 60);
  return m < 60 ? `${m} min` : `${Math.round(m / 60)} h`;
}

/** Recebe o estado atual e todas as mudanças seguintes. */
export function subscribe(fn: (s: Snapshot) => void) {
  listen<Snapshot>("state", (e) => fn(e.payload));
  invoke<Snapshot>("get_state").then(fn);
}

export function decide(id: string, decision: string) {
  return invoke("decide", { id, decision }).catch((err) => console.warn(err));
}

/** O que o mascote deve encenar agora, em ordem de prioridade. */
export type Mood =
  | "alert" | "read" | "edit" | "bash" | "search" | "web" | "agent" | "think"
  | "happy" | "wave" | "idle" | "sleep" | "pack";

export function toolMood(tool: string): Mood {
  if (tool === "Read" || tool === "NotebookRead") return "read";
  if (["Edit", "MultiEdit", "Write", "NotebookEdit", "TodoWrite"].includes(tool)) return "edit";
  if (tool === "Bash" || tool === "BashOutput" || tool === "KillShell") return "bash";
  if (tool === "Grep" || tool === "Glob") return "search";
  if (tool === "WebFetch" || tool === "WebSearch") return "web";
  if (tool === "Task" || tool === "Agent") return "agent";
  return "think";
}

/** A sessão mais relevante para o mascote e a nuvem mostrarem. */
export function focusSession(snap: Snapshot): Session | undefined {
  const by = (st: Status) => snap.sessions.find((s) => s.status === st);
  // A sessão fixada na lista vale, mas quem espera uma resposta sua passa na frente.
  const pinned = snap.sessions.find((s) => s.id === snap.focus);
  return by("permission") ?? by("waiting") ?? pinned ?? by("working") ?? snap.sessions[0];
}

export function moodOf(snap: Snapshot): Mood {
  if (snap.pending.length) return "alert";
  const s = focusSession(snap);
  if (!s) return "sleep";
  if (s.compacting) return "pack";
  if (s.status === "working") return s.current ? toolMood(s.current.tool) : "think";
  if (s.status === "waiting") return "wave";
  if (s.finished_at && Date.now() - s.finished_at < HAPPY_MS) return "happy";
  // Sem atividade há mais de 10 minutos: cochila.
  return Date.now() - s.updated_at > 10 * 60_000 ? "sleep" : "idle";
}

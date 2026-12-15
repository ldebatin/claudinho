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
  created_at: number;
};
export type Snapshot = { sessions: Session[]; pending: Pending[] };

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

/** Partes do título da sessão. */
export type TitlePart = { kind: "worktree" | "branch" | "folder"; text: string };

/**
 * Título da sessão: worktree · branch · pasta, sem repetir partes iguais (ex.:
 * a pasta atual é a própria raiz da worktree). Duas abas na mesma branch, em
 * worktrees diferentes, ficam distinguíveis.
 */
export function sessionTitleParts(s: Pick<Session, "worktree" | "branch" | "project">): TitlePart[] {
  const parts: TitlePart[] = [];
  const add = (kind: TitlePart["kind"], text: string | null) => {
    if (text && !parts.some((p) => p.text === text)) parts.push({ kind, text });
  };
  add("worktree", s.worktree);
  add("branch", s.branch);
  add("folder", s.project);
  return parts;
}

export function sessionTitle(s: Pick<Session, "worktree" | "branch" | "project">): string {
  return sessionTitleParts(s).map((p) => p.text).join(" · ");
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
  // Quem espera uma resposta sua vem antes de quem só está trabalhando.
  return by("permission") ?? by("waiting") ?? by("working") ?? snap.sessions[0];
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

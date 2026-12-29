import { isMap, LineCounter, parseDocument, stringify } from "yaml";

export type Kind = "orchestrator" | "sub_orchestrator" | "agent" | "team";
/** Kinds that are agents in this team (not a linked team). */
export const AGENT_KINDS: Kind[] = ["orchestrator", "sub_orchestrator", "agent"];

export interface Thread {
  to: string;
  when: string;
}

/** Another Studio team. Without `url` it runs in Studio; with one, it is called at `{url}/invocations`. */
export interface TeamLink {
  team: string;
  url?: string;
  token?: string;
}

export interface McpRef {
  server: string;
  command?: string;
  /** Remote server (https, or http on this PC). */
  url?: string;
  args?: string[];
  env?: Record<string, string>;
  token?: string;
  token_env?: string;
  /** Extra HTTP headers for a `url` server; each value is `keychain:<name>`. */
  headers?: Record<string, string>;
}

export interface Agent {
  id: string;
  kind: Kind;
  name?: string;
  model: string;
  prompt: string;
  calls: Thread[];
  mcp: McpRef[];
  skills: string[];
  /** Only for `kind: team`. */
  link?: TeamLink;
  at?: [number, number];
}

/** Spoken replies on the deployed chat page. */
export interface Voice {
  /** A microphone button; what is said is written into the message box. */
  input?: boolean;
  output?: boolean;
  /** A voice name, lowercase such as `anushka`. */
  speaker?: string;
}
/** How the deployed chat page behaves. Everything is off unless set. */
export interface Chat {
  /** Language codes offered in the page's picker, such as `hi-IN`. */
  languages?: string[];
  voice?: Voice;
}
export interface Team {
  version: number;
  name: string;
  description?: string;
  chat?: Chat;
  agents: Agent[];
}
/** Languages Sarvam's text to speech speaks (same list as `sarvam-studio-core`'s `speech::LANGUAGES`). */
export const CHAT_LANGUAGES: { code: string; name: string }[] = [
  { code: "en-IN", name: "English" },
  { code: "hi-IN", name: "Hindi" },
  { code: "bn-IN", name: "Bengali" },
  { code: "gu-IN", name: "Gujarati" },
  { code: "kn-IN", name: "Kannada" },
  { code: "ml-IN", name: "Malayalam" },
  { code: "mr-IN", name: "Marathi" },
  { code: "od-IN", name: "Odia" },
  { code: "pa-IN", name: "Punjabi" },
  { code: "ta-IN", name: "Tamil" },
  { code: "te-IN", name: "Telugu" },
];
/** A speaker name as the API writes it: lowercase letters, digits and `_`, up to 40. */
export const validSpeaker = (s: string) => /^[a-z0-9_]{1,40}$/.test(s);

export interface Problem {
  message: string;
  line: number | null;
}

export const KIND_LABEL: Record<Kind, string> = {
  orchestrator: "Orchestrator",
  sub_orchestrator: "Sub-orchestrator",
  agent: "Agent",
  team: "Linked team",
};

const ID = /^[a-z0-9_-]{1,40}$/;
const KEYCHAIN = /^keychain:.*\S/;
/** Headers an MCP server may not be given (same list as `sarvam-studio-core`). */
const RESERVED_HEADERS = ["host", "content-type", "content-length", "accept", "mcp-session-id"];

/** An HTTP header name (RFC 9110 token) of at most 64 characters. */
export function validHeaderName(n: string) {
  return /^[A-Za-z0-9!#$%&'*+.^_`|~-]{1,64}$/.test(n) && !RESERVED_HEADERS.includes(n.toLowerCase());
}

/** Same rule as `sarvam-studio-core`: https anywhere, plain http only to this PC. */
export function validMcpUrl(u: string) {
  return !/\s/.test(u) && (/^https:\/\/.+/.test(u) || /^http:\/\/(127\.0\.0\.1|localhost)([:/]|$)/.test(u));
}
const str = (v: unknown) => (typeof v === "string" ? v : "");
const list = <T>(v: unknown): T[] => (Array.isArray(v) ? (v as T[]) : []);

function toAgent(v: Record<string, unknown>): Agent {
  const at = Array.isArray(v.at) && v.at.length === 2 ? ([Number(v.at[0]) || 0, Number(v.at[1]) || 0] as [number, number]) : undefined;
  const l = v.link && typeof v.link === "object" ? (v.link as Record<string, unknown>) : null;
  const link: TeamLink | undefined = l
    ? { team: str(l.team), ...(typeof l.url === "string" ? { url: l.url } : {}), ...(typeof l.token === "string" ? { token: l.token } : {}) }
    : undefined;
  return {
    id: str(v.id),
    kind: (["orchestrator", "sub_orchestrator", "agent", "team"].includes(str(v.kind)) ? v.kind : "agent") as Kind,
    name: typeof v.name === "string" ? v.name : undefined,
    model: str(v.model),
    prompt: str(v.prompt),
    calls: list<Record<string, unknown>>(v.calls).map((c) => ({ to: str(c?.to), when: str(c?.when) })),
    mcp: list<McpRef>(v.mcp).filter((m) => m && typeof m.server === "string"),
    skills: list<unknown>(v.skills).filter((s): s is string => typeof s === "string"),
    ...(link ? { link } : {}),
    at,
  };
}

function toChat(v: unknown): Chat | undefined {
  if (!v || typeof v !== "object" || Array.isArray(v)) return undefined;
  const c = v as Record<string, unknown>;
  const out: Chat = {};
  const languages = list<unknown>(c.languages).filter((l): l is string => typeof l === "string");
  if (languages.length) out.languages = languages;
  if (c.voice && typeof c.voice === "object") {
    const x = c.voice as Record<string, unknown>;
    const voice: Voice = {};
    if (x.input === true) voice.input = true;
    if (x.output === true) voice.output = true;
    if (typeof x.speaker === "string") voice.speaker = x.speaker;
    if (Object.keys(voice).length) out.voice = voice;
  }
  return out;
}
/** Parse `team.yml`. Syntax errors carry their line. */
export function parseTeam(text: string): { team: Team | null; problems: Problem[] } {
  const lc = new LineCounter();
  const doc = parseDocument(text, { lineCounter: lc, uniqueKeys: true });
  if (doc.errors.length) {
    return { team: null, problems: doc.errors.map((e) => ({ message: e.message.split("\n")[0], line: e.linePos?.[0].line ?? null })) };
  }
  if (!isMap(doc.contents)) return { team: null, problems: [{ message: "a team file is a YAML map", line: 1 }] };
  let v: Record<string, unknown>;
  try {
    v = doc.toJS({ maxAliasCount: 50 }) as Record<string, unknown>;
  } catch (e) {
    return { team: null, problems: [{ message: String((e as Error).message), line: null }] };
  }
  const team: Team = {
    version: Number(v.version) || 0,
    name: str(v.name),
    description: typeof v.description === "string" ? v.description : undefined,
    chat: toChat(v.chat),
    agents: list<Record<string, unknown>>(v.agents).filter((a) => a && typeof a === "object").map(toAgent),
  };
  return { team, problems: validate(team).map((p) => locate(p, text)) };
}

/** Drop an empty `headers` map, as the Rust side does. */
function cleanMcp(m: McpRef): McpRef {
  if (!m.headers || Object.keys(m.headers).length) return m;
  const rest = { ...m };
  delete rest.headers;
  return rest;
}

/** Only what is set, as the Rust side writes it. */
function chatToYaml(c: Chat): Record<string, unknown> {
  const o: Record<string, unknown> = {};
  if (c.languages?.length) o.languages = c.languages;
  const voice: Record<string, unknown> = {};
  if (c.voice?.input) voice.input = true;
  if (c.voice?.output) voice.output = true;
  if (c.voice?.speaker !== undefined) voice.speaker = c.voice.speaker;
  if (Object.keys(voice).length) o.voice = voice;
  return o;
}
/** YAML in the same shape and key order the Rust side writes. */
export function teamToYaml(t: Team): string {
  const agents = t.agents.map((a) => {
    const o: Record<string, unknown> = { id: a.id, kind: a.kind };
    if (a.name) o.name = a.name;
    if (a.kind !== "team" || a.model) o.model = a.model;
    if (a.kind !== "team" || a.prompt) o.prompt = a.prompt;
    if (a.link) o.link = a.link;
    if (a.calls.length) o.calls = a.calls.map((c) => ({ to: c.to, when: c.when }));
    if (a.mcp.length) o.mcp = a.mcp.map(cleanMcp);
    if (a.skills.length) o.skills = a.skills;
    if (a.at) o.at = a.at.map(Math.round);
    return o;
  });
  const root: Record<string, unknown> = { version: t.version, name: t.name };
  if (t.description) root.description = t.description;
  if (t.chat) root.chat = chatToYaml(t.chat);
  root.agents = agents;
  return stringify(root, { indentSeq: false, lineWidth: 0 });
}

function locate(p: Problem, text: string): Problem {
  const lines = text.split(/\r?\n/);
  for (const id of p.message.split("'").filter((_, i) => i % 2 === 1)) {
    for (const key of ["id", "to"]) {
      const i = lines.findIndex((l) => l.trim().replace(/^- /, "") === `${key}: ${id}`);
      if (i >= 0) return { ...p, line: i + 1 };
    }
  }
  return p;
}

const problem = (message: string): Problem => ({ message, line: null });

/** The same rules as `sarvam-studio-core`'s `Team::validate`. */
export function validate(t: Team): Problem[] {
  const out: Problem[] = [];
  if (t.version !== 1) out.push(problem("version must be 1"));
  if (!t.name.trim()) out.push(problem("name is empty"));
  if (t.chat) {
    const seen = new Set<string>();
    for (const l of t.chat.languages ?? []) {
      if (!CHAT_LANGUAGES.some((x) => x.code === l)) out.push(problem(`chat: language '${l}' isn't supported; use a code such as hi-IN or ta-IN`));
      else if (seen.has(l)) out.push(problem(`chat: language '${l}' is listed twice`));
      seen.add(l);
    }
    const s = t.chat.voice?.speaker;
    if (s !== undefined) {
      if (!validSpeaker(s)) out.push(problem(`chat: speaker '${s}' must be 1-40 of a-z, 0-9 or _`));
      if (!t.chat.voice?.output) out.push(problem("chat: a speaker is set but voice output is off"));
    }
  }
  const ids = new Set<string>();
  for (const a of t.agents) {
    if (!ID.test(a.id)) out.push(problem(`agent id '${a.id}' must be 1-40 of a-z, 0-9, _ or -`));
    else if (ids.has(a.id)) out.push(problem(`agent id '${a.id}' is used twice`));
    ids.add(a.id);
    if (a.kind === "team") {
      const l = a.link;
      if (!l) out.push(problem(`linked team '${a.id}' has no project`));
      else {
        if (!ID.test(l.team)) out.push(problem(`linked team '${a.id}' needs a Studio project`));
        if (l.url !== undefined && !validMcpUrl(l.url)) out.push(problem(`linked team '${a.id}': url must be https://, or http:// on this PC`));
        if (l.token !== undefined && !KEYCHAIN.test(l.token)) out.push(problem(`linked team '${a.id}': token must be keychain:<name>, never the token itself`));
      }
      if (a.calls.length || a.mcp.length || a.skills.length) out.push(problem(`linked team '${a.id}' can't have calls, MCP servers or skills; its own team has them`));
      continue;
    }
    if (a.link) out.push(problem(`agent '${a.id}' has a link but is not a linked team`));
    if (!a.model.trim()) out.push(problem(`agent '${a.id}' has no model`));
    for (const m of a.mcp) {
      if (m.url !== undefined && !validMcpUrl(m.url)) out.push(problem(`agent '${a.id}': MCP url must be https://, or http:// on this PC`));
      if (m.token !== undefined && !/^keychain:.+/.test(m.token)) {
        out.push(problem(`agent '${a.id}': MCP token must be keychain:<name>, never the token itself`));
      }
      const headers = Object.entries(m.headers ?? {});
      if (headers.length && m.url === undefined) out.push(problem(`agent '${a.id}': MCP server '${m.server}' has headers but no url`));
      for (const [k, v] of headers) {
        if (!validHeaderName(k)) out.push(problem(`agent '${a.id}': MCP server '${m.server}' can't set the header '${k}'`));
        else if (k.toLowerCase() === "authorization" && m.token !== undefined) {
          out.push(problem(`agent '${a.id}': MCP server '${m.server}' has a token and an Authorization header; keep one`));
        }
        if (!KEYCHAIN.test(v)) out.push(problem(`agent '${a.id}': MCP header '${k}' must be keychain:<name>, never the value itself`));
      }
    }
  }
  const roots = t.agents.filter((a) => a.kind === "orchestrator").length;
  if (roots === 0) out.push(problem("a team needs one orchestrator"));
  if (roots > 1) out.push(problem(`a team has one orchestrator, not ${roots}`));
  const caller = new Map<string, string>();
  for (const a of t.agents) {
    for (const c of a.calls) {
      const b = t.agents.find((x) => x.id === c.to);
      if (!b) out.push(problem(`'${a.id}' calls unknown agent '${c.to}'`));
      else if (b.id === a.id) out.push(problem(`'${a.id}' calls itself`));
      else if (b.kind === "orchestrator") out.push(problem(`'${a.id}' calls the orchestrator '${c.to}'`));
      else if (caller.has(c.to)) out.push(problem(`'${c.to}' is called by both '${caller.get(c.to)}' and '${a.id}'`));
      else caller.set(c.to, a.id);
    }
  }
  for (const a of t.agents) {
    let cur = a.id;
    let steps = 0;
    let loop = false;
    while (caller.has(cur)) {
      cur = caller.get(cur)!;
      if (cur === a.id || ++steps > t.agents.length) {
        loop = true;
        out.push(problem(`'${a.id}' is part of a loop of calls`));
        break;
      }
    }
    const reached = t.agents.find((x) => x.id === cur)?.kind === "orchestrator";
    if (!loop && !reached && a.kind !== "orchestrator") out.push(problem(`'${a.id}' is not connected to the orchestrator`));
  }
  return out;
}

/** Why `from` can't get a thread to `to`, or null. */
export function cannotConnect(t: Team, from: string, to: string): string | null {
  const a = t.agents.find((x) => x.id === from);
  const b = t.agents.find((x) => x.id === to);
  if (!a || !b) return "Both ends must be agents.";
  if (a.id === b.id) return "An agent can't call itself.";
  if (a.kind === "team") return "A linked team hands work on inside its own project.";
  if (b.kind === "orchestrator") return "Nobody calls the orchestrator; it is where every chat starts.";
  if (a.calls.some((c) => c.to === to)) return "These two are already connected.";
  const caller = t.agents.find((x) => x.calls.some((c) => c.to === to));
  if (caller) return `'${to}' is already called by '${caller.id}'. Each agent has one caller.`;
  // Would `to` end up above `from`?
  let cur: string | undefined = from;
  while (cur) {
    if (cur === to) return "That would make a loop.";
    const id: string = cur;
    cur = t.agents.find((x) => x.calls.some((c) => c.to === id))?.id;
  }
  return null;
}

export function newAgentId(t: Team, kind: Kind): string {
  const base = kind === "orchestrator" ? "lead" : kind === "sub_orchestrator" ? "desk" : kind === "team" ? "linked" : "agent";
  let id = base;
  for (let n = 2; t.agents.some((a) => a.id === id); n++) id = `${base}-${n}`;
  return id;
}

/** Size of a card on the canvas, with a little space around it. */
const CARD_W = 264;
const CARD_H = 112;
/**
 * Where to put a new card so it does not land on top of another one.
 * Tries the wanted spot first, then fills a row of three, then the next row down.
 */
export function freeSpot(t: Team, x: number, y: number): [number, number] {
  // Same default positions as the canvas uses for cards that have no saved position.
  const where = (a: Agent, i: number): [number, number] => [
    a.at?.[0] ?? (i % 4) * 280,
    a.at?.[1] ?? Math.floor(i / 4) * 180 + (a.kind === "orchestrator" ? 0 : 160),
  ];
  const taken = (px: number, py: number) =>
    t.agents.some((a, i) => {
      const [ax, ay] = where(a, i);
      return Math.abs(ax - px) < CARD_W && Math.abs(ay - py) < CARD_H;
    });
  for (let k = 0; k < 60; k++) {
    const px = Math.round((x + (k % 3) * CARD_W) / 8) * 8;
    const py = Math.round((y + Math.floor(k / 3) * CARD_H) / 8) * 8;
    if (!taken(px, py)) return [px, py];
  }
  return [Math.round(x / 8) * 8, Math.round(y / 8) * 8];
}
/** True when removing this agent would lose something the user wrote or connected. */
export function hasContent(a: Agent): boolean {
  return a.prompt.trim() !== "" || a.calls.length > 0 || a.mcp.length > 0 || a.skills.length > 0;
}
export function removeAgent(t: Team, id: string): Team {
  return { ...t, agents: t.agents.filter((a) => a.id !== id).map((a) => ({ ...a, calls: a.calls.filter((c) => c.to !== id) })) };
}

export function updateAgent(t: Team, id: string, patch: Partial<Agent>): Team {
  return { ...t, agents: t.agents.map((a) => (a.id === id ? { ...a, ...patch } : a)) };
}

import { KeyRound, Pencil, Plug, Plus, Settings2, Sparkles, Trash2, TriangleAlert, X } from "lucide-react";
import { useEffect, useState } from "react";
import type { Resources, StudioApi, TeamSummary } from "./api";
import { KindIcon } from "./canvas";
import { AGENT_KINDS, cannotConnect, KIND_LABEL, validHeaderName, validMcpUrl, type Agent, type McpRef, type Team } from "./team";

const field = "w-full rounded-lg border border-line bg-bg px-2.5 py-1.5 text-[13px] text-fg outline-none placeholder:text-faint focus:border-accent";
const label = "mb-1.5 block text-[12px] font-medium text-faint";
const hint = "text-[12px] leading-snug text-faint";
const slug = (s: string) => s.toLowerCase().replace(/[^a-z0-9_-]+/g, "-").replace(/^-+|-+$/g, "").slice(0, 40);
const keychainName = (ref?: string) => ref?.replace(/^keychain:/, "") ?? "";

interface Props {
  api: StudioApi;
  team: Team;
  /** Id of the open team, so it can't link to itself. */
  teamId: string | null;
  teams: TeamSummary[];
  agent: Agent;
  resources: Resources;
  onResources: (r: Resources) => void;
  /** A saved skill was deleted from disk (and from saved teams). */
  onSkillDeleted: (id: string) => void;
  onChange: (patch: Partial<Agent>) => void;
  onConnect: (to: string) => void;
  onDisconnect: (to: string) => void;
  onRemove: () => void;
  onClose: () => void;
}

/** A password box that saves to the keychain as `name`. The value never enters the team file. */
function SecretField({ api, name, ariaLabel, onRemove }: { api: StudioApi; name: string; ariaLabel: string; onRemove: () => void }) {
  const [value, setValue] = useState("");
  const [saved, setSaved] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    if (name) api.hasToken(name).then(setSaved, () => setSaved(false));
  }, [api, name]);
  return (
    <form
      className="flex gap-1.5"
      onSubmit={(e) => {
        e.preventDefault();
        setError(null);
        api.setToken(name, value.trim()).then(
          () => (setValue(""), setSaved(true)),
          (err) => setError(String(err)),
        );
      }}
    >
      <input
        className={field}
        type="password"
        autoComplete="off"
        aria-label={ariaLabel}
        placeholder={saved ? "Saved. Paste to replace" : "Paste the value"}
        value={value}
        onChange={(e) => setValue(e.target.value)}
      />
      <button type="submit" className="studio-btn" disabled={!value.trim()}>
        Save
      </button>
      <button type="button" className="studio-icon-btn" aria-label={`Remove ${ariaLabel.toLowerCase()}`} onClick={onRemove}>
        <X size={14} />
      </button>
      {error && <p className="text-[12px] text-danger">{error}</p>}
    </form>
  );
}

/** A bearer token kept in the keychain; `token` is `keychain:<name>`. */
function Token({ api, token, suggest, owner, onChange }: { api: StudioApi; token?: string; suggest: string; owner: string; onChange: (t: string | undefined) => void }) {
  const name = keychainName(token);
  if (!name) {
    return (
      <button type="button" className="studio-link mt-1.5" onClick={() => onChange(`keychain:${slug(suggest) || "token"}`)}>
        <KeyRound size={12} /> Add a token
      </button>
    );
  }
  return (
    <div className="mt-2">
      <SecretField api={api} name={name} ariaLabel={`Token for ${owner}`} onRemove={() => onChange(undefined)} />
    </div>
  );
}

/** Custom headers of a URL server. Values live in the keychain as `<server>-<header>`. */
function Headers({ api, mcp, onChange }: { api: StudioApi; mcp: McpRef; onChange: (m: McpRef) => void }) {
  const [open, setOpen] = useState(false);
  const [name, setName] = useState("");
  const [value, setValue] = useState("");
  const [error, setError] = useState<string | null>(null);
  const headers = mcp.headers ?? {};
  const set = (h: Record<string, string>) => onChange({ ...mcp, headers: Object.keys(h).length ? h : undefined });
  const why = headerProblem(name, headers, !!mcp.token);
  return (
    <div className="mt-2 grid gap-1.5">
      {Object.entries(headers).map(([h, ref]) => (
        <div key={h} className="grid gap-1">
          <span className="text-[12px] text-fg">{h}</span>
          <SecretField
            api={api}
            name={keychainName(ref)}
            ariaLabel={`Header ${h} of ${mcp.server}`}
            onRemove={() => {
              const next = { ...headers };
              delete next[h];
              set(next);
            }}
          />
        </div>
      ))}
      {open ? (
        <form
          className="grid gap-1.5"
          onSubmit={(e) => {
            e.preventDefault();
            if (why || !value.trim()) return;
            const kn = slug(`${mcp.server}-${name}`);
            api.setToken(kn, value.trim()).then(
              () => {
                set({ ...headers, [name.trim()]: `keychain:${kn}` });
                setName("");
                setValue("");
                setOpen(false);
              },
              (err) => setError(String(err)),
            );
          }}
        >
          <input className={field} autoFocus aria-label="Header name" placeholder="X-API-Key" value={name} onChange={(e) => setName(e.target.value)} />
          <input className={field} type="password" autoComplete="off" aria-label="Header value" placeholder="Value (kept in the keychain)" value={value} onChange={(e) => setValue(e.target.value)} />
          {name.trim() && why && <p className="text-[12px] text-danger">{why}</p>}
          {error && <p className="text-[12px] text-danger">{error}</p>}
          <div className="flex justify-end gap-1.5">
            <button type="button" className="studio-btn" onClick={() => setOpen(false)}>
              Cancel
            </button>
            <button type="submit" className="studio-btn studio-btn-primary" disabled={!!why || !value.trim()}>
              Add header
            </button>
          </div>
        </form>
      ) : (
        <button type="button" className="studio-link" onClick={() => setOpen(true)}>
          <Plus size={12} /> Add a header
        </button>
      )}
    </div>
  );
}

function headerProblem(name: string, taken: Record<string, string>, hasToken: boolean): string | null {
  const n = name.trim();
  if (!n) return "Name the header.";
  if (!validHeaderName(n)) return `Studio can't set the header '${n}'.`;
  if (Object.keys(taken).some((k) => k.toLowerCase() === n.toLowerCase())) return `This server already has a ${n} header.`;
  if (n.toLowerCase() === "authorization" && hasToken) return "This server has a token, which already sends Authorization.";
  return null;
}

interface HeaderRow {
  name: string;
  value: string;
}

function AddMcp({ api, resources, taken, onAdd }: { api: StudioApi; resources: Resources; taken: string[]; onAdd: (m: McpRef) => void }) {
  const [open, setOpen] = useState(false);
  const [url, setUrl] = useState("");
  const [name, setName] = useState("");
  const [token, setToken] = useState("");
  const [rows, setRows] = useState<HeaderRow[]>([]);
  const [error, setError] = useState<string | null>(null);
  const known = resources.mcpServers.filter((s) => !taken.includes(s));
  const auto = (() => {
    try {
      return slug(new URL(url).hostname.split(".").slice(-2, -1)[0] ?? "");
    } catch {
      return "";
    }
  })();
  const server = slug(name) || auto;
  const bad = url.trim() !== "" && !validMcpUrl(url.trim());
  const dup = taken.includes(server);
  const filled = rows.filter((r) => r.name.trim() || r.value.trim());
  const rowProblem = filled
    .map((r, i) => (!r.value.trim() ? `Give the ${r.name.trim() || "header"} header a value.` : headerProblem(r.name, Object.fromEntries(filled.slice(0, i).map((x) => [x.name.trim(), ""])), !!token.trim())))
    .find(Boolean);
  const reset = () => {
    setUrl("");
    setName("");
    setToken("");
    setRows([]);
    setError(null);
    setOpen(false);
  };
  if (!open) {
    return (
      <div className="mt-2 flex flex-wrap gap-1.5">
        <button type="button" className="studio-btn" onClick={() => setOpen(true)}>
          <Plus size={14} /> Server by URL
        </button>
        {known.length > 0 && (
          <select className="studio-btn appearance-none pr-3" aria-label="Add an installed MCP server" value="" onChange={(e) => e.target.value && onAdd({ server: e.target.value })}>
            <option value="">Installed server…</option>
            {known.map((s) => (
              <option key={s}>{s}</option>
            ))}
          </select>
        )}
      </div>
    );
  }
  return (
    <form
      className="mt-2 grid gap-1.5 rounded-lg border border-line p-2.5"
      onSubmit={async (e) => {
        e.preventDefault();
        if (bad || dup || !server || rowProblem) return;
        setError(null);
        try {
          const m: McpRef = { server, url: url.trim() };
          if (token.trim()) {
            await api.setToken(server, token.trim());
            m.token = `keychain:${server}`;
          }
          if (filled.length) {
            m.headers = {};
            for (const r of filled) {
              const kn = slug(`${server}-${r.name.trim()}`);
              await api.setToken(kn, r.value.trim());
              m.headers[r.name.trim()] = `keychain:${kn}`;
            }
          }
          onAdd(m);
          reset();
        } catch (err) {
          setError(String(err));
        }
      }}
    >
      <input className={field} autoFocus aria-label="Server URL" placeholder="https://example.com/mcp" value={url} onChange={(e) => setUrl(e.target.value)} />
      <input className={field} aria-label="Server name" placeholder={auto || "Name"} value={name} onChange={(e) => setName(e.target.value)} />
      <input
        className={field}
        type="password"
        autoComplete="off"
        aria-label="Server token"
        placeholder="Bearer token (optional)"
        value={token}
        onChange={(e) => setToken(e.target.value)}
      />
      {rows.map((r, i) => (
        <div key={i} className="flex gap-1.5">
          <input
            className={field}
            aria-label={`Header ${i + 1} name`}
            placeholder="X-API-Key"
            value={r.name}
            onChange={(e) => setRows(rows.map((x, j) => (j === i ? { ...x, name: e.target.value } : x)))}
          />
          <input
            className={field}
            type="password"
            autoComplete="off"
            aria-label={`Header ${i + 1} value`}
            placeholder="Value"
            value={r.value}
            onChange={(e) => setRows(rows.map((x, j) => (j === i ? { ...x, value: e.target.value } : x)))}
          />
          <button type="button" className="studio-icon-btn" aria-label={`Remove header ${i + 1}`} onClick={() => setRows(rows.filter((_, j) => j !== i))}>
            <X size={14} />
          </button>
        </div>
      ))}
      <button type="button" className="studio-link justify-self-start" onClick={() => setRows([...rows, { name: "", value: "" }])}>
        <Plus size={12} /> Add a header
      </button>
      <p className={hint}>The token and header values are kept in this PC's keychain, not in the team file.</p>
      {bad && <p className="text-[12px] text-danger">Use https://, or http:// only for a server on this PC.</p>}
      {dup && <p className="text-[12px] text-danger">This agent already has a server named {server}.</p>}
      {rowProblem && <p className="text-[12px] text-danger">{rowProblem}</p>}
      {error && <p className="text-[12px] text-danger">{error}</p>}
      <div className="flex justify-end gap-1.5">
        <button type="button" className="studio-btn" onClick={reset}>
          Cancel
        </button>
        <button type="submit" className="studio-btn studio-btn-primary" disabled={!url.trim() || bad || dup || !server || !!rowProblem}>
          Add server
        </button>
      </div>
    </form>
  );
}

/** Create a skill, or edit the saved skill `editing` (its name stays). */
function SkillForm({ api, editing, onDone, onCancel }: { api: StudioApi; editing?: string; onDone: (id: string) => void; onCancel: () => void }) {
  const [name, setName] = useState(editing ?? "");
  const [description, setDescription] = useState("");
  const [instructions, setInstructions] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(!!editing);
  useEffect(() => {
    if (!editing) return;
    api.getSkill(editing).then(
      (s) => (setDescription(s.description), setInstructions(s.instructions), setLoading(false)),
      (err) => (setError(String(err)), setLoading(false)),
    );
  }, [api, editing]);
  return (
    <form
      className="mt-2 grid gap-1.5 rounded-lg border border-line p-2.5"
      aria-label={editing ? `Edit skill ${editing}` : "New skill"}
      onSubmit={(e) => {
        e.preventDefault();
        setError(null);
        const done = editing ? api.updateSkill(editing, description, instructions) : api.createSkill(slug(name), description, instructions);
        done.then(
          (s) => onDone(s.id),
          (err) => setError(String(err)),
        );
      }}
    >
      <input className={field} autoFocus={!editing} readOnly={!!editing} aria-label="Skill name" placeholder="refund-policy" value={name} onChange={(e) => setName(e.target.value)} />
      <input className={field} aria-label="When to use it" placeholder="When to use it, e.g. questions about refunds" value={description} onChange={(e) => setDescription(e.target.value)} />
      <textarea className={`${field} min-h-24 resize-y`} aria-label="Instructions" placeholder="What the agent should know and do." value={instructions} onChange={(e) => setInstructions(e.target.value)} />
      {editing && <p className={hint}>Changes apply to every team that uses this skill.</p>}
      {error && <p className="text-[12px] text-danger">{error}</p>}
      <div className="flex justify-end gap-1.5">
        <button type="button" className="studio-btn" onClick={onCancel}>
          Cancel
        </button>
        <button type="submit" className="studio-btn studio-btn-primary" disabled={loading || !slug(name) || !description.trim() || !instructions.trim()}>
          {editing ? "Save skill" : "Create skill"}
        </button>
      </div>
    </form>
  );
}

function Skills({ api, agent, resources, onResources, onSkillDeleted, onChange }: Pick<Props, "api" | "agent" | "resources" | "onResources" | "onSkillDeleted" | "onChange">) {
  const [form, setForm] = useState<{ editing?: string } | null>(null);
  const [manage, setManage] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const reload = () => api.resources().then(onResources, () => {});
  const saved = (s: string) => resources.skills.find((x) => x.id === s || x.name === s);
  const free = resources.skills.filter((s) => !agent.skills.includes(s.id) && !agent.skills.includes(s.name));

  const remove = async (id: string, name: string) => {
    setError(null);
    try {
      const used = await api.skillUsage(id);
      const where = used.length ? ` It is used by ${used.join(", ")} and will be taken off them.` : " No saved team uses it.";
      if (!window.confirm(`Delete the skill '${name}' from this PC?${where}`)) return;
      await api.deleteSkill(id);
      onSkillDeleted(id);
      await reload();
    } catch (err) {
      setError(String(err));
    }
  };

  return (
    <section aria-label="Skills">
      <span className={label}>Skills</span>
      <div className="flex flex-wrap gap-1.5">
        {agent.skills.map((s) => (
          <span key={s} className="studio-tag" data-kind="skill">
            <Sparkles size={11} aria-hidden /> {s}
            {saved(s) && (
              <button type="button" className="ml-0.5 rounded hover:text-fg" aria-label={`Edit skill ${s}`} onClick={() => setForm({ editing: saved(s)!.id })}>
                <Pencil size={11} />
              </button>
            )}
            <button type="button" className="-mr-1 rounded hover:text-danger" aria-label={`Remove skill ${s}`} onClick={() => onChange({ skills: agent.skills.filter((x) => x !== s) })}>
              <X size={12} />
            </button>
          </span>
        ))}
      </div>
      {form ? (
        <SkillForm
          key={form.editing ?? "new"}
          api={api}
          editing={form.editing}
          onCancel={() => setForm(null)}
          onDone={(id) => {
            reload();
            if (!form.editing) onChange({ skills: [...agent.skills, id] });
            setForm(null);
          }}
        />
      ) : (
        <div className="mt-2 flex flex-wrap gap-1.5">
          <button type="button" className="studio-btn" onClick={() => setForm({})}>
            <Plus size={14} /> New skill
          </button>
          {free.length > 0 && (
            <select className="studio-btn appearance-none pr-3" aria-label="Add a saved skill" value="" onChange={(e) => e.target.value && onChange({ skills: [...agent.skills, e.target.value] })}>
              <option value="">Saved skill…</option>
              {free.map((s) => (
                <option key={s.id} value={s.id} title={s.description}>
                  {s.name}
                </option>
              ))}
            </select>
          )}
        </div>
      )}
      {resources.skills.length > 0 && (
        <button type="button" className="studio-link mt-2" aria-expanded={manage} onClick={() => setManage(!manage)}>
          <Settings2 size={12} /> {manage ? "Hide saved skills" : "Manage saved skills"}
        </button>
      )}
      {manage && (
        <ul className="mt-2 grid gap-1 rounded-lg border border-line p-1.5" aria-label="Saved skills">
          {resources.skills.map((s) => (
            <li key={s.id} className="flex items-center gap-2 rounded-md px-1.5 py-1 text-[13px] text-fg hover:bg-raised">
              <span className="min-w-0 flex-1">
                <span className="block truncate">{s.name}</span>
                {s.description && <span className="block truncate text-[11px] text-faint">{s.description}</span>}
              </span>
              <button type="button" className="studio-icon-btn" aria-label={`Edit saved skill ${s.name}`} onClick={() => setForm({ editing: s.id })}>
                <Pencil size={14} />
              </button>
              <button type="button" className="studio-icon-btn hover:!text-danger" aria-label={`Delete saved skill ${s.name}`} onClick={() => remove(s.id, s.name)}>
                <Trash2 size={14} />
              </button>
            </li>
          ))}
        </ul>
      )}
      {error && <p className="mt-1.5 text-[12px] text-danger">{error}</p>}
    </section>
  );
}

/** A node that stands for another Studio team. */
function LinkedTeam({ api, teamId, teams, agent, onChange, onRemove, onClose }: Pick<Props, "api" | "teamId" | "teams" | "agent" | "onChange" | "onRemove" | "onClose">) {
  const link = agent.link ?? { team: "" };
  const choices = teams.filter((t) => t.id !== teamId);
  const project = teams.find((t) => t.id === link.team);
  const [url, setUrl] = useState(link.url ?? "");
  useEffect(() => setUrl(link.url ?? ""), [agent.id, link.url]);
  const badUrl = url.trim() !== "" && !validMcpUrl(url.trim());
  const title = agent.name || project?.name || "Linked team";

  return (
    <div className="grid gap-5 p-4">
      <div className="flex items-center gap-3">
        <KindIcon kind="team" size={18} />
        <span className="min-w-0 flex-1 truncate text-[15px] font-medium text-fg">{title}</span>
        <button type="button" className="studio-icon-btn" aria-label="Close" onClick={onClose}>
          <X size={16} />
        </button>
      </div>

      <label>
        <span className={label}>Project</span>
        <select
          className={field}
          aria-label="Linked project"
          value={link.team}
          onChange={(e) => {
            const t = teams.find((x) => x.id === e.target.value);
            onChange({ link: { ...link, team: e.target.value }, name: t?.name });
          }}
        >
          <option value="">Pick a Studio project…</option>
          {link.team && !project && <option value={link.team}>{agent.name || link.team} (missing)</option>}
          {choices.map((t) => (
            <option key={t.id} value={t.id}>
              {t.name}
            </option>
          ))}
        </select>
        {link.team && !project && !link.url && (
          <p className="mt-1.5 flex gap-1.5 text-[12px] text-warning">
            <TriangleAlert size={13} className="mt-0.5 shrink-0" /> Linked project is missing. Pick another, or set a URL.
          </p>
        )}
        <p className={`${hint} mt-1.5`}>Work handed to this card goes to that project's orchestrator.</p>
      </label>

      <label>
        <span className={label}>URL (optional)</span>
        <input
          className={field}
          aria-label="Linked team URL"
          placeholder="https://booking.example.com"
          value={url}
          onChange={(e) => {
            setUrl(e.target.value);
            const v = e.target.value.trim();
            if (!v) {
              const next = { ...link };
              delete next.url;
              delete next.token;
              onChange({ link: next });
            } else if (validMcpUrl(v)) onChange({ link: { ...link, url: v } });
          }}
        />
        {badUrl && <p className="mt-1.5 text-[12px] text-danger">Use https://, or http:// only for a server on this PC.</p>}
        <p className={`${hint} mt-1.5`}>
          {link.url
            ? `Calls go to ${link.url.replace(/\/+$/, "")}/invocations, where that team is deployed or exported.`
            : "Without a URL, Studio runs that team itself and deploys it with this one. Exports need a URL."}
        </p>
      </label>

      {link.url && (
        <section aria-label="Linked team token">
          <span className={label}>Token</span>
          <Token
            api={api}
            token={link.token}
            suggest={link.team || agent.id}
            owner={title}
            onChange={(t) => {
              const next = { ...link, token: t };
              if (!t) delete next.token;
              onChange({ link: next });
            }}
          />
          <p className={`${hint} mt-1.5`}>Sent as a bearer token. Match the other team's STUDIO_AUTH_TOKEN.</p>
        </section>
      )}

      <button type="button" className="studio-btn justify-center text-danger" onClick={onRemove}>
        <Trash2 size={14} /> Remove linked team
      </button>
    </div>
  );
}

export function Inspector(props: Props) {
  const { api, team, agent, resources, onChange, onConnect, onDisconnect, onRemove, onClose } = props;
  if (agent.kind === "team") return <LinkedTeam {...props} />;
  const targets = team.agents.filter((b) => !cannotConnect(team, agent.id, b.id));
  const models = resources.models.length ? resources.models : ["sarvam-105b", "sarvam-30b"];
  const taken = agent.mcp.map((m) => m.server);
  const nameOf = (b: Agent | undefined, id: string) => (b?.kind === "team" ? `${b.name || b.link?.team || id} (linked team)` : b?.name || id);

  return (
    <div className="grid gap-5 p-4">
      <div className="flex items-center gap-3">
        <KindIcon kind={agent.kind} size={18} />
        <input
          className="min-w-0 flex-1 bg-transparent text-[15px] font-medium text-fg outline-none placeholder:text-faint"
          aria-label="Name"
          placeholder={agent.id}
          value={agent.name ?? ""}
          onChange={(e) => onChange({ name: e.target.value || undefined })}
        />
        <button type="button" className="studio-icon-btn" aria-label="Close" onClick={onClose}>
          <X size={16} />
        </button>
      </div>

      <div role="radiogroup" aria-label="Kind" className="grid grid-cols-3 gap-1 rounded-lg bg-raised p-1">
        {AGENT_KINDS.map((k) => (
          <button
            key={k}
            type="button"
            role="radio"
            aria-checked={agent.kind === k}
            data-kind={k}
            className="studio-seg"
            disabled={k === "orchestrator" && agent.kind !== "orchestrator" && team.agents.some((a) => a.kind === "orchestrator")}
            onClick={() => onChange({ kind: k })}
          >
            {KIND_LABEL[k].replace("Sub-orchestrator", "Sub-orch.")}
          </button>
        ))}
      </div>

      <label>
        <span className={label}>Model</span>
        <select className={field} value={agent.model} onChange={(e) => onChange({ model: e.target.value })}>
          {[...new Set([agent.model, ...models])].filter(Boolean).map((m) => (
            <option key={m}>{m}</option>
          ))}
        </select>
      </label>

      <label>
        <span className={label}>Instructions</span>
        <textarea
          className={`${field} min-h-32 resize-y leading-relaxed`}
          placeholder="What this agent does and how it answers."
          value={agent.prompt}
          onChange={(e) => onChange({ prompt: e.target.value })}
        />
      </label>

      <section aria-label="Hands work to">
        <span className={label}>Hands work to</span>
        <div className="grid gap-2">
          {agent.calls.map((c, i) => {
            const b = team.agents.find((x) => x.id === c.to);
            const n = nameOf(b, c.to);
            return (
              <div key={c.to} className="rounded-lg border border-line p-2.5">
                <div className="flex items-center gap-2 text-[13px] text-fg">
                  {b && <KindIcon kind={b.kind} size={12} />}
                  <span className="min-w-0 flex-1 truncate">{n}</span>
                  <button type="button" className="studio-icon-btn" aria-label={`Stop handing work to ${b?.name || c.to}`} onClick={() => onDisconnect(c.to)}>
                    <Trash2 size={14} />
                  </button>
                </div>
                <input
                  className={`${field} mt-2`}
                  aria-label={`When to hand work to ${b?.name || c.to}`}
                  placeholder="When, e.g. the user asks about refunds"
                  value={c.when}
                  onChange={(e) => onChange({ calls: agent.calls.map((x, j) => (j === i ? { ...x, when: e.target.value } : x)) })}
                />
              </div>
            );
          })}
        </div>
        {targets.length > 0 ? (
          <select className={`${field} mt-2`} aria-label="Connect an agent" value="" onChange={(e) => e.target.value && onConnect(e.target.value)}>
            <option value="">Connect an agent…</option>
            {targets.map((t) => (
              <option key={t.id} value={t.id}>
                {nameOf(t, t.id)}
              </option>
            ))}
          </select>
        ) : (
          agent.calls.length === 0 && <p className="text-[13px] text-faint">Add agents or linked teams, then drag from the dot under this card to theirs.</p>
        )}
      </section>

      <section aria-label="MCP servers">
        <span className={label}>MCP servers</span>
        <div className="grid gap-2">
          {agent.mcp.map((m, i) => {
            const set = (n: McpRef) => onChange({ mcp: agent.mcp.map((x, j) => (j === i ? n : x)) });
            return (
              <div key={m.server} className="rounded-lg border border-line p-2.5">
                <div className="flex items-center gap-2 text-[13px] text-fg">
                  <Plug size={14} className="shrink-0 text-faint" aria-hidden />
                  <span className="min-w-0 flex-1">
                    <span className="block truncate">{m.server}</span>
                    {m.url && <span className="block truncate text-[11px] text-faint">{m.url}</span>}
                  </span>
                  <button type="button" className="studio-icon-btn" aria-label={`Remove ${m.server}`} onClick={() => onChange({ mcp: agent.mcp.filter((_, j) => j !== i) })}>
                    <Trash2 size={14} />
                  </button>
                </div>
                <Token
                  api={api}
                  token={m.token}
                  suggest={m.server}
                  owner={m.server}
                  onChange={(t) => {
                    const n = { ...m, token: t };
                    if (!t) {
                      delete n.token;
                      delete n.token_env;
                    }
                    set(n);
                  }}
                />
                {m.url && <Headers api={api} mcp={m} onChange={set} />}
              </div>
            );
          })}
        </div>
        <AddMcp api={api} resources={resources} taken={taken} onAdd={(m) => onChange({ mcp: [...agent.mcp, m] })} />
      </section>

      <Skills {...props} />

      <button type="button" className="studio-btn justify-center text-danger" onClick={onRemove}>
        <Trash2 size={14} /> Remove {agent.kind === "agent" ? "agent" : KIND_LABEL[agent.kind].toLowerCase()}
      </button>
    </div>
  );
}

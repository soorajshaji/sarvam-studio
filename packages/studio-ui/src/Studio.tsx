import {
  Background,
  BackgroundVariant,
  Controls,
  ReactFlow,
  ReactFlowProvider,
  useReactFlow,
  type Connection,
  type EdgeChangeset,
  type NodeChangeset,
} from "@xyflow/react";
import "@xyflow/react/dist/base.css";
import { Check, Download, FileUp, LoaderCircle, Minus, Package, Plus, Rocket, Settings as SettingsIcon, Settings2, Trash2, TriangleAlert, X } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { Deployed, ExportStep, Exported, Resources, StudioApi, TeamSummary } from "./api";
import { AgentNodeView, KindIcon, ThreadEdgeView, type AgentNode, type ThreadEdge } from "./canvas";
import { DeployCard } from "./Deploy";
import { Inspector } from "./Inspector";
import { NewTeamForm } from "./NewTeam";
import { SettingsPanel } from "./Settings";
import { useTheme } from "./theme";
import { cannotConnect, freeSpot, hasContent, KIND_LABEL, newAgentId, parseTeam, removeAgent, teamToYaml, updateAgent, type Agent, type Kind, type Problem, type Team } from "./team";
import "./studio.css";

const nodeTypes = { agent: AgentNodeView };
const edgeTypes = { thread: ThreadEdgeView };
const AGENT_MIME = "application/x-sarvam-agent";
const SAVE_DELAY = 600;
const KINDS = Object.keys(KIND_LABEL) as Kind[];
/** The export pipeline, in order, before the app reports each step. */
const EXPORT_STEPS: ExportStep[] = [
  { id: "folder", label: "Choose folder", status: "running", detail: null },
  { id: "files", label: "Write team files", status: "running", detail: null },
  { id: "image-amd64", label: "Build image for linux/amd64", status: "running", detail: null },
  { id: "image-arm64", label: "Build image for linux/arm64", status: "running", detail: null },
];
const field = "w-full rounded-lg border border-line bg-bg px-2.5 py-1.5 text-[13px] text-fg outline-none focus:border-accent";

interface Props {
  api: StudioApi;
  /**
   * Show Studio's own Settings (theme and API key) and apply the saved theme.
   * For the standalone app; leave it off when the host app has its own settings.
   */
  settings?: boolean;
}

/** Sarvam Studio: build a team of agents on a canvas and deploy it. */
export function Studio(props: Props) {
  return (
    <ReactFlowProvider>
      <StudioInner {...props} />
    </ReactFlowProvider>
  );
}

function StudioInner({ api, settings = false }: Props) {
  const [theme, setTheme] = useTheme(settings);
  const flow = useReactFlow();
  const wrap = useRef<HTMLDivElement>(null);
  const [teams, setTeams] = useState<TeamSummary[]>([]);
  const [teamId, setTeamId] = useState<string | null>(null);
  const [team, setTeam] = useState<Team | null>(null);
  const [problems, setProblems] = useState<Problem[]>([]);
  const [dirty, setDirty] = useState(false);
  const [selected, setSelected] = useState<string | null>(null);
  const [panel, setPanel] = useState<"team" | "problems" | "settings" | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [resources, setResources] = useState<Resources>({ mcpServers: [], skills: [], models: [] });
  const [deployed, setDeployed] = useState<Deployed | null>(null);
  const [showLink, setShowLink] = useState(false);
  const [busy, setBusy] = useState(false);
  const [pipeline, setPipeline] = useState<{ steps: (ExportStep | null)[]; result: Exported | null; error: string | null } | null>(null);
  const [hasKey, setHasKey] = useState(true);
  const [key, setKey] = useState("");

  const refresh = useCallback(() => api.list().then(setTeams).catch(() => {}), [api]);

  useEffect(() => {
    refresh();
    api.resources().then(setResources).catch(() => {});
    api.hasApiKey().then(setHasKey, () => {});
  }, [api, refresh]);

  const open = useCallback(
    async (id: string) => {
      const parsed = parseTeam(await api.load(id));
      setTeamId(id);
      setTeam(parsed.team);
      setProblems(parsed.problems);
      setSelected(null);
      setPanel(null);
      setDirty(false);
      setShowLink(false);
      const s = await api.status().catch(() => null);
      const d = s?.deployed.find((x) => x.id === id);
      setDeployed(d?.url ? d : null);
      requestAnimationFrame(() => flow.fitView({ padding: 0.35, maxZoom: 1, duration: 0 }));
    },
    [api, flow],
  );

  useEffect(() => {
    if (!teamId && teams.length) open(teams[0].id).catch((e) => setNotice(String(e)));
  }, [teams, teamId, open]);

  // Autosave; the server's check is the final word on problems.
  useEffect(() => {
    if (!dirty || !teamId || !team) return;
    const t = setTimeout(() => {
      api
        .save(teamId, teamToYaml(team))
        .then((p) => {
          setProblems(p);
          setDirty(false);
          refresh();
        })
        .catch((e) => setNotice(String(e)));
    }, SAVE_DELAY);
    return () => clearTimeout(t);
  }, [api, dirty, teamId, team, refresh]);

  const edit = useCallback((next: Team) => {
    setTeam(next);
    setProblems(parseTeam(teamToYaml(next)).problems);
    setDirty(true);
  }, []);

  // Linked teams show their project's current name.
  useEffect(() => {
    if (!team || !teams.length) return;
    let changed = false;
    const agents = team.agents.map((a) => {
      const t = a.kind === "team" ? teams.find((x) => x.id === a.link?.team) : undefined;
      if (!t || t.name === a.name) return a;
      changed = true;
      return { ...a, name: t.name };
    });
    if (changed) edit({ ...team, agents });
  }, [team, teams, edit]);

  const broken = useMemo(() => new Set(problems.flatMap((p) => p.message.split("'").filter((_, i) => i % 2 === 1))), [problems]);

  const nodes: AgentNode[] = useMemo(
    () =>
      (team?.agents ?? []).map((a, i) => ({
        id: a.id,
        type: "agent",
        position: { x: a.at?.[0] ?? (i % 4) * 280, y: a.at?.[1] ?? Math.floor(i / 4) * 180 + (a.kind === "orchestrator" ? 0 : 160) },
        data: {
          agent: a,
          broken: broken.has(a.id),
          missing: a.kind === "team" && !!a.link?.team && !a.link.url && !teams.some((t) => t.id === a.link?.team),
        },
        selected: a.id === selected,
        ariaLabel: `${KIND_LABEL[a.kind]} ${a.name || a.id}`,
      })),
    [team, broken, selected, teams],
  );
  const edges: ThreadEdge[] = useMemo(
    () =>
      (team?.agents ?? []).flatMap((a) =>
        a.calls.map((c) => ({ id: `${a.id}>${c.to}`, source: a.id, target: c.to, type: "thread" as const, data: { when: c.when }, ariaLabel: `${a.id} hands work to ${c.to}` })),
      ),
    [team],
  );

  const onNodesChange = (changes: NodeChangeset<AgentNode>) => {
    if (!team) return;
    let next = team;
    for (const c of changes.toArray()) {
      if (c.type === "position" && c.position) next = updateAgent(next, c.id, { at: [Math.round(c.position.x), Math.round(c.position.y)] });
      if (c.type === "select" && c.selected) {
        setSelected(c.id);
        setPanel(null);
      }
      if (c.type === "remove") {
        // A deleted card is saved at once and cannot be undone, so ask first when it holds anything.
        const a = next.agents.find((x) => x.id === c.id);
        if (a && hasContent(a) && !window.confirm(`Delete "${a.name || a.id}"? Its instructions and connections are lost, and this cannot be undone.`)) continue;
        next = removeAgent(next, c.id);
      }
    }
    if (next !== team) edit(next);
  };

  const onEdgesChange = (changes: EdgeChangeset<ThreadEdge>) => {
    if (!team) return;
    let next = team;
    for (const c of changes.toArray()) {
      if (c.type === "remove") {
        const [from, to] = c.id.split(">");
        next = updateAgent(next, from, { calls: next.agents.find((a) => a.id === from)!.calls.filter((x) => x.to !== to) });
      }
      if (c.type === "select" && c.selected) setSelected(c.id.split(">")[0]);
    }
    if (next !== team) edit(next);
  };

  const connect = (from: string, to: string) => {
    if (!team) return;
    const why = cannotConnect(team, from, to);
    if (why) return setNotice(why);
    const a = team.agents.find((x) => x.id === from)!;
    edit(updateAgent(team, from, { calls: [...a.calls, { to, when: "" }] }));
    setNotice(null);
  };

  const addAgent = (kind: Kind, at?: { x: number; y: number }) => {
    if (!team) return;
    if (kind === "orchestrator" && team.agents.some((a) => a.kind === "orchestrator")) {
      return setNotice("A team has one orchestrator. Add a sub-orchestrator instead.");
    }
    const id = newAgentId(team, kind);
    const r = wrap.current?.getBoundingClientRect();
    const pos = at ?? flow.screenToFlowPosition({ x: (r?.left ?? 0) + (r?.width ?? 800) / 2 - 116, y: (r?.top ?? 0) + (r?.height ?? 600) / 2 - 30 });
    // Dropped by hand: where the user put it. Added by click: the nearest free spot, so cards never stack.
    const xy: [number, number] = at ? [Math.round(pos.x), Math.round(pos.y)] : freeSpot(team, pos.x, pos.y);
    const added: Agent =
      kind === "team"
        ? { id, kind, model: "", prompt: "", calls: [], mcp: [], skills: [], link: { team: "" }, at: xy }
        : {
            id,
            kind,
            name: `${KIND_LABEL[kind]} ${team.agents.filter((a) => a.kind === kind).length + 1}`,
            model: team.agents.find((a) => a.model)?.model || "sarvam-105b",
            prompt: "",
            calls: [],
            mcp: [],
            skills: [],
            at: xy,
          };
    edit({ ...team, agents: [...team.agents, added] });
    setSelected(id);
    setPanel(null);
  };

  const [naming, setNaming] = useState(false);
  const closeNaming = useCallback(() => setNaming(false), []);
  /** Errors stay in the form, so the name can be fixed there. */
  const newTeam = async (name: string) => {
    const id = await api.create(name);
    setNaming(false);
    await refresh();
    await open(id);
  };

  const importTeam = async () => {
    const id = await api.importFile().catch((e) => (setNotice(String(e)), null));
    if (id) {
      await refresh();
      await open(id);
    }
  };

  const deleteTeam = async () => {
    if (!teamId || !window.confirm("Delete this team? Its link stops working.")) return;
    await api.remove(teamId);
    setTeamId(null);
    setTeam(null);
    await refresh();
  };

  const deploy = async () => {
    if (!teamId || !team) return;
    if (problems.length) {
      setPanel("problems");
      return setNotice("Fix the problems first.");
    }
    setBusy(true);
    try {
      const p = await api.save(teamId, teamToYaml(team));
      setDirty(false);
      if (p.length) {
        setProblems(p);
        setPanel("problems");
        return;
      }
      const d = await api.deploy(teamId);
      setDeployed(d);
      setShowLink(true);
      if (d.linked?.length) {
        const names = d.linked.map((id) => teams.find((t) => t.id === id)?.name ?? id);
        setNotice(`Also deployed the linked ${names.length === 1 ? "team" : "teams"} ${names.join(", ")}.`);
      }
      refresh();
    } catch (e) {
      setNotice(String(e));
    } finally {
      setBusy(false);
    }
  };

  const exportRunnable = async () => {
    if (!teamId || !team) return;
    if (problems.length) {
      setPanel("problems");
      return setNotice("Fix the problems first.");
    }
    const local = team.agents.find((a) => a.kind === "team" && !a.link?.url);
    if (local) {
      setSelected(local.id);
      return setNotice(`Linked team '${local.name || local.id}' needs a URL to export. Deploy or export that team, then set its URL.`);
    }
    setBusy(true);
    try {
      const p = await api.save(teamId, teamToYaml(team));
      setDirty(false);
      if (p.length) {
        setProblems(p);
        setPanel("problems");
        return;
      }
      // Steps not yet reported stay null (waiting).
      setPipeline({ steps: [{ ...EXPORT_STEPS[0] }, null, null, null], result: null, error: null });
      const onStep = (s: ExportStep) =>
        setPipeline((cur) => {
          if (!cur) return cur;
          const i = EXPORT_STEPS.findIndex((x) => x.id === s.id);
          const steps = cur.steps.slice();
          if (steps[0]) steps[0] = { ...steps[0], status: "done" };
          if (i > 0) steps[i] = s;
          return { ...cur, steps };
        });
      const done = await api.exportTeam(teamId, onStep);
      if (!done) return setPipeline(null);
      setPipeline((cur) => (cur ? { ...cur, result: done } : cur));
    } catch (e) {
      setPipeline((cur) => (cur ? { ...cur, error: String(e) } : cur));
      setNotice(String(e));
    } finally {
      setBusy(false);
    }
  };
  const undeploy = async () => {
    if (!teamId) return;
    await api.undeploy(teamId).catch((e) => setNotice(String(e)));
    setDeployed(null);
    setShowLink(false);
    refresh();
  };

  const agent = team?.agents.find((a) => a.id === selected) ?? null;
  const pick = (id: string) => {
    if (!team?.agents.some((a) => a.id === id)) return;
    setSelected(id);
    setPanel(null);
    const n = nodes.find((x) => x.id === id);
    if (n) flow.setCenter(n.position.x + 116, n.position.y + 30, { zoom: Math.max(flow.getZoom(), 0.9), duration: 300 });
  };

  const settingsButton = settings && (
    <button
      type="button"
      className="studio-float inline-flex h-10 w-10 items-center justify-center text-fg"
      aria-label="Settings"
      title="Settings"
      aria-pressed={panel === "settings"}
      onClick={() => (setSelected(null), setPanel(panel === "settings" ? null : "settings"))}
    >
      <SettingsIcon size={16} />
    </button>
  );
  const settingsPanel = settings && panel === "settings" && (
    <aside className="studio-float studio-pop absolute top-16 right-3 z-20 max-h-[calc(100%-5rem)] w-[340px] overflow-y-auto text-left" aria-label="Settings">
      <SettingsPanel
        api={api}
        theme={theme}
        onTheme={setTheme}
        onKeySaved={() => (setHasKey(true), api.resources().then(setResources, () => {}))}
        onClose={() => setPanel(null)}
      />
    </aside>
  );

  if (!teams.length && !team) {
    return (
      <div className="studio relative flex h-full flex-col items-center justify-center gap-4 bg-bg p-8 text-center">
        {settings && <div className="absolute top-3 right-3 z-10">{settingsButton}</div>}
        {settingsPanel}
        <div className="flex gap-2" aria-hidden>
          {KINDS.map((k) => (
            <KindIcon key={k} kind={k} size={18} />
          ))}
        </div>
        <div className="text-[20px] font-medium text-fg">Build a team of agents</div>
        <p className="max-w-md text-[14px] leading-relaxed text-faint">
          An orchestrator takes each chat and hands work to the agents you connect to it. Deploy the team to get a chat link.
        </p>
        {naming ? (
          <NewTeamForm onCreate={newTeam} onClose={closeNaming} />
        ) : (
          <div className="flex gap-2">
            <button type="button" className="studio-btn studio-btn-primary" data-new-team onClick={() => setNaming(true)}>
              <Plus size={16} /> New team
            </button>
            <button type="button" className="studio-btn" onClick={importTeam}>
              <FileUp size={16} /> Import a team
            </button>
          </div>
        )}
        {notice && <p className="text-[13px] text-danger">{notice}</p>}
      </div>
    );
  }

  const status = dirty ? "Saving…" : "Saved";

  return (
    <div className="studio relative h-full w-full overflow-hidden bg-bg">
      <div
        ref={wrap}
        className="absolute inset-0"
        onDragOver={(e) => {
          if (e.dataTransfer.types.includes(AGENT_MIME)) e.preventDefault();
        }}
        onDrop={(e) => {
          const k = e.dataTransfer.getData(AGENT_MIME) as Kind;
          if (k) {
            e.preventDefault();
            addAgent(k, flow.screenToFlowPosition({ x: e.clientX - 116, y: e.clientY - 30 }));
          }
        }}
      >
        <ReactFlow
          nodes={nodes}
          edges={edges}
          nodeTypes={nodeTypes}
          edgeTypes={edgeTypes}
          onNodesChange={onNodesChange}
          onEdgesChange={onEdgesChange}
          onConnect={(c: Connection) => c.source && c.target && connect(c.source, c.target)}
          isValidConnection={(c) => !!team && !!c.source && !!c.target && !cannotConnect(team, c.source, c.target)}
          onPaneClick={() => {
            setSelected(null);
            setPanel(null);
          }}
          minZoom={0.3}
          maxZoom={1.75}
          snapToGrid
          snapGrid={[8, 8]}
          proOptions={{ hideAttribution: true }}
          deleteKeyCode={["Delete"]}
        >
          <Background variant={BackgroundVariant.Dots} gap={20} size={1.2} color="var(--dot)" />
          <Controls showInteractive={false} position="bottom-left" />
        </ReactFlow>
      </div>

      {/* Top left: team */}
      <div className="studio-float absolute top-3 left-3 z-10 flex items-center gap-1 p-1">
        <select
          aria-label="Team"
          className="h-8 max-w-52 rounded-lg bg-transparent px-2 text-[13px] font-medium text-fg outline-none hover:bg-raised"
          value={teamId ?? ""}
          onChange={(e) => open(e.target.value)}
        >
          {teams.map((t) => (
            <option key={t.id} value={t.id}>
              {t.name}
            </option>
          ))}
        </select>
        <button type="button" className="studio-icon-btn" aria-label="Team settings" title="Team settings" aria-pressed={panel === "team"} onClick={() => (setSelected(null), setPanel(panel === "team" ? null : "team"))}>
          <Settings2 size={16} />
        </button>
        <span className="mx-1 h-5 w-px bg-line" aria-hidden />
        <button
          type="button"
          className="studio-icon-btn"
          aria-label="New team"
          title="New team"
          aria-expanded={naming}
          aria-pressed={naming}
          data-new-team
          onClick={() => setNaming(!naming)}
        >
          <Plus size={16} />
        </button>
        <button type="button" className="studio-icon-btn" aria-label="Import a team" title="Import a team" onClick={importTeam}>
          <FileUp size={16} />
        </button>
        <button type="button" className="studio-icon-btn" aria-label="Export this team" title="Export this team" onClick={() => teamId && api.exportFile(teamId)}>
          <Download size={16} />
        </button>
        <button type="button" className="studio-icon-btn hover:!text-danger" aria-label="Delete team" title="Delete team" onClick={deleteTeam}>
          <Trash2 size={16} />
        </button>
        {problems.length > 0 ? (
          <button type="button" className="ml-1 inline-flex h-7 items-center gap-1.5 rounded-lg bg-warning-soft px-2 text-[12px] text-warning" onClick={() => (setSelected(null), setPanel("problems"))}>
            <TriangleAlert size={13} /> {problems.length} to fix
          </button>
        ) : (
          <span className="px-2 text-[12px] text-faint" aria-live="polite">
            {status}
          </span>
        )}
      </div>

      {naming && <NewTeamForm className="absolute top-16 left-3" onCreate={newTeam} onClose={closeNaming} />}

      {/* Top right: deploy */}
      <div className="absolute top-3 right-3 z-10 flex items-center gap-2">
        {settingsButton}
        {deployed && (
          <button type="button" className="studio-float inline-flex h-10 items-center gap-2 px-3 text-[13px] text-fg" onClick={() => setShowLink((s) => !s)}>
            <span className="studio-live-dot" aria-hidden /> Live
          </button>
        )}
        <button type="button" className="studio-float inline-flex h-10 items-center gap-2 px-3 text-[13px] text-fg" disabled={busy || !team} onClick={exportRunnable} title="Export a folder that runs without Studio">
          <Package size={16} /> Export
        </button>
        <button type="button" className="studio-btn studio-btn-primary h-10 rounded-xl px-4 shadow-pop" disabled={busy || !team} onClick={deploy}>
          <Rocket size={16} /> {busy ? "Deploying…" : deployed ? "Redeploy" : "Deploy"}
        </button>
      </div>
      {showLink && deployed && <DeployCard url={deployed.url} onClose={() => setShowLink(false)} onUndeploy={undeploy} onOpen={() => api.openUrl(deployed.url).catch((e) => setNotice(String(e)))} />}
      {pipeline && (
        <div className="studio-float absolute top-16 right-3 z-20 w-[340px] p-4 text-[13px] text-fg" role="status" aria-live="polite">
          <div className="mb-3 flex items-center justify-between">
            <span className="font-medium">Export</span>
            {!busy && (
              <button type="button" className="text-faint hover:text-fg" aria-label="Close" onClick={() => setPipeline(null)}>
                <X size={14} />
              </button>
            )}
          </div>
          <ol className="flex flex-col gap-2">
            {EXPORT_STEPS.map((def, i) => {
              const s = pipeline.steps[i];
              const status = s?.status ?? "waiting";
              return (
                <li key={def.id} className="flex items-start gap-2">
                  <span className="mt-0.5 flex h-4 w-4 shrink-0 items-center justify-center">
                    {status === "done" && <Check size={14} className="text-accent" />}
                    {status === "running" && <LoaderCircle size={14} className="animate-spin" />}
                    {(status === "skipped" || status === "waiting") && <Minus size={14} className="text-faint" />}
                    {status === "failed" && <X size={14} className="text-danger" />}
                  </span>
                  <span className={status === "waiting" || status === "skipped" ? "text-faint" : ""}>
                    {s?.label ?? def.label}
                    {s?.detail && <span className="block break-all text-[12px] text-faint">{s.detail}</span>}
                  </span>
                </li>
              );
            })}
          </ol>
          {pipeline.result && (
            <div className="mt-3 border-t border-line pt-3">
              <div className="break-all">Exported to {pipeline.result.path}</div>
              <div className="mt-1 text-faint">Open README.md there to run it.</div>
              {pipeline.result.notes.map((n) => (
                <div key={n} className="mt-1 text-[12px] text-faint">{n}</div>
              ))}
            </div>
          )}
          {pipeline.error && <div className="mt-3 border-t border-line pt-3 text-danger">{pipeline.error}</div>}
        </div>
      )}

      {!hasKey && (
        <form
          className="studio-float absolute top-16 left-3 z-10 flex items-center gap-2 p-2 text-[13px] text-fg"
          onSubmit={(e) => {
            e.preventDefault();
            api.setApiKey(key).then(
              () => (setHasKey(true), setKey(""), api.resources().then(setResources)),
              (err) => setNotice(String(err)),
            );
          }}
        >
          <span className="pl-1">Add your Sarvam API key to deploy.</span>
          <input type="password" autoComplete="off" aria-label="Sarvam API key" className="h-8 w-56 rounded-lg border border-line bg-bg px-2" value={key} onChange={(e) => setKey(e.target.value)} />
          <button type="submit" className="studio-btn" disabled={!key.trim()}>
            Save
          </button>
        </form>
      )}

      {/* Bottom: add */}
      <div className="studio-float absolute bottom-4 left-1/2 z-10 flex -translate-x-1/2 items-center gap-1 p-1.5" role="toolbar" aria-label="Add to the team">
        {KINDS.map((k) => (
          <button
            key={k}
            type="button"
            draggable
            className="studio-dock-btn"
            title={`Click or drag to add ${KIND_LABEL[k].toLowerCase()}`}
            onDragStart={(e) => {
              e.dataTransfer.setData(AGENT_MIME, k);
              e.dataTransfer.effectAllowed = "copy";
            }}
            onClick={() => addAgent(k)}
          >
            <KindIcon kind={k} size={14} /> {KIND_LABEL[k]}
          </button>
        ))}
      </div>

      {notice && (
        <div role="status" className="studio-float studio-pop absolute bottom-20 left-1/2 z-20 flex max-w-[min(520px,90%)] -translate-x-1/2 items-center gap-3 px-3 py-2 text-[13px] text-fg">
          {notice}
          <button type="button" className="studio-icon-btn size-6" onClick={() => setNotice(null)} aria-label="Dismiss">
            <X size={14} />
          </button>
        </div>
      )}

      {settingsPanel}

      {/* Right: details */}
      {(agent || (panel && panel !== "settings")) && team && (
        <aside className="studio-float studio-pop absolute top-16 right-3 bottom-3 z-10 w-[340px] overflow-y-auto" aria-label="Details">
          {agent ? (
            <Inspector
              api={api}
              team={team}
              teamId={teamId}
              teams={teams}
              agent={agent}
              resources={resources}
              onResources={setResources}
              onSkillDeleted={(id) => edit({ ...team, agents: team.agents.map((a) => (a.skills.includes(id) ? { ...a, skills: a.skills.filter((s) => s !== id) } : a)) })}
              onChange={(p) => edit(updateAgent(team, agent.id, p))}
              onConnect={(to) => connect(agent.id, to)}
              onDisconnect={(to) => edit(updateAgent(team, agent.id, { calls: agent.calls.filter((c) => c.to !== to) }))}
              onRemove={() => {
                edit(removeAgent(team, agent.id));
                setSelected(null);
              }}
              onClose={() => setSelected(null)}
            />
          ) : (
            <div className="grid gap-4 p-4">
              <div className="flex items-center justify-between">
                <span className="text-[15px] font-medium text-fg">{panel === "team" ? "Team" : "To fix"}</span>
                <button type="button" className="studio-icon-btn" aria-label="Close" onClick={() => setPanel(null)}>
                  <X size={16} />
                </button>
              </div>
              {panel === "team" && (
                <>
                  <label>
                    <span className="mb-1.5 block text-[12px] font-medium text-faint">Name</span>
                    <input className={field} value={team.name} onChange={(e) => edit({ ...team, name: e.target.value })} />
                  </label>
                  <label>
                    <span className="mb-1.5 block text-[12px] font-medium text-faint">What it is for</span>
                    <textarea
                      className={`${field} min-h-24 resize-y`}
                      placeholder="Shown at the top of the chat page."
                      value={team.description ?? ""}
                      onChange={(e) => edit({ ...team, description: e.target.value || undefined })}
                    />
                  </label>
                </>
              )}
              {problems.length === 0 ? (
                panel === "problems" && <p className="text-[13px] text-faint">Nothing to fix.</p>
              ) : (
                <ul className="grid gap-1" aria-label="Problems">
                  {problems.map((p, i) => {
                    const id = p.message.split("'")[1];
                    return (
                      <li key={i}>
                        <button type="button" className="flex w-full gap-2 rounded-lg px-2 py-1.5 text-left text-[13px] leading-snug text-fg hover:bg-raised" onClick={() => id && pick(id)}>
                          <TriangleAlert size={14} className="mt-0.5 shrink-0 text-warning" />
                          {p.message}
                        </button>
                      </li>
                    );
                  })}
                </ul>
              )}
            </div>
          )}
        </aside>
      )}
    </div>
  );
}

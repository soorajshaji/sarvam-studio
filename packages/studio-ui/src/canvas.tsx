import {
  BaseEdge,
  EdgeLabelRenderer,
  getSmoothStepPath,
  Handle,
  Position,
  type Edge,
  type EdgeProps,
  type Node,
  type NodeProps,
} from "@xyflow/react";
import { Boxes, Bot, Plug, Sparkles, TriangleAlert, Waypoints, Workflow } from "lucide-react";
import type { Agent, Kind } from "./team";

/** `missing`: a linked team whose project no longer exists. */
export type AgentNode = Node<{ agent: Agent; broken: boolean; missing?: boolean }, "agent">;
export type ThreadEdge = Edge<{ when: string }, "thread">;

export const KIND_ICON: Record<Kind, typeof Bot> = { orchestrator: Workflow, sub_orchestrator: Waypoints, agent: Bot, team: Boxes };
const KIND_SHORT: Record<Kind, string> = { orchestrator: "Orchestrator", sub_orchestrator: "Sub-orchestrator", agent: "Agent", team: "Linked team" };

/** Where a linked team runs: "in Studio" or the URL's host. */
export function linkWhere(a: Agent) {
  if (!a.link?.url) return "in Studio";
  try {
    return new URL(a.link.url).host;
  } catch {
    return a.link.url;
  }
}

export function KindIcon({ kind, size = 16 }: { kind: Kind; size?: number }) {
  const Icon = KIND_ICON[kind];
  return (
    <span className="studio-kind-icon" data-kind={kind} aria-hidden>
      <Icon size={size} strokeWidth={2} />
    </span>
  );
}

/** Every kind is the same card; colour and icon tell them apart. */
export function AgentNodeView({ data, selected }: NodeProps<AgentNode>) {
  const { agent, broken, missing } = data;
  if (agent.kind === "team") {
    return (
      <div className="studio-node" data-kind="team" data-selected={selected || undefined}>
        <Handle type="target" position={Position.Top} className="studio-handle" />
        <div className="studio-card">
          <KindIcon kind="team" />
          <div className="min-w-0 flex-1">
            <div className="studio-card-name">{agent.name || agent.link?.team || "Pick a project"}</div>
            <div className="studio-card-meta">
              {missing ? "Linked project is missing" : `Linked team · ${linkWhere(agent)}`}
            </div>
          </div>
          {(broken || missing) && <TriangleAlert className="size-4 shrink-0 text-warning" aria-label="Has a problem" />}
        </div>
      </div>
    );
  }
  const tags = [
    ...agent.mcp.map((m) => ({ key: `m:${m.server}`, label: m.server, kind: "mcp" as const })),
    ...agent.skills.map((s) => ({ key: `s:${s}`, label: s, kind: "skill" as const })),
  ];
  return (
    <div className="studio-node" data-kind={agent.kind} data-selected={selected || undefined}>
      {agent.kind === "orchestrator" && <div className="studio-entry">User message</div>}
      {agent.kind !== "orchestrator" && <Handle type="target" position={Position.Top} className="studio-handle" />}
      <div className="studio-card">
        <KindIcon kind={agent.kind} />
        <div className="min-w-0 flex-1">
          <div className="studio-card-name">{agent.name || agent.id}</div>
          <div className="studio-card-meta">
            {KIND_SHORT[agent.kind]} · {agent.model}
          </div>
        </div>
        {broken && <TriangleAlert className="size-4 shrink-0 text-warning" aria-label="Has a problem" />}
      </div>
      {tags.length > 0 && (
        <div className="studio-tags">
          {tags.slice(0, 4).map((t) => (
            <span key={t.key} className="studio-tag" data-kind={t.kind} title={t.kind === "mcp" ? `MCP: ${t.label}` : `Skill: ${t.label}`}>
              {t.kind === "mcp" ? <Plug size={11} aria-hidden /> : <Sparkles size={11} aria-hidden />}
              <span className="truncate">{t.label}</span>
            </span>
          ))}
          {tags.length > 4 && <span className="studio-tag">+{tags.length - 4}</span>}
        </div>
      )}
      <Handle type="source" position={Position.Bottom} className="studio-handle" />
    </div>
  );
}

export function ThreadEdgeView(p: EdgeProps<ThreadEdge>) {
  const [path, x, y] = getSmoothStepPath({ ...p, borderRadius: 12 });
  const when = p.data?.when.trim();
  return (
    <>
      <BaseEdge id={p.id} path={path} className="studio-edge" interactionWidth={18} markerEnd={p.markerEnd} />
      {when && (
        <EdgeLabelRenderer>
          <div className="studio-edge-label nodrag nopan" style={{ transform: `translate(-50%, -50%) translate(${x}px, ${y}px)` }} title={when}>
            {when}
          </div>
        </EdgeLabelRenderer>
      )}
    </>
  );
}

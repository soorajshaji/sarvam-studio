import type { Problem } from "./team";

export interface TeamSummary {
  id: string;
  name: string;
  deployed: boolean;
}

export interface Resources {
  mcpServers: string[];
  skills: Skill[];
  models: string[];
}

export interface Deployed {
  id: string;
  url: string;
  /** Linked teams deployed along with this one. */
  linked?: string[];
}

/** A saved skill's editable parts. */
export interface SkillFile {
  id: string;
  description: string;
  instructions: string;
}

/** One stage of an export, as the Studio reports it. */
export interface ExportStep {
  id: string;
  label: string;
  status: "running" | "done" | "skipped" | "failed";
  detail: string | null;
}

export interface Exported {
  path: string;
  notes: string[];
}

export interface Skill {
  id: string;
  name: string;
  description: string;
}

export interface Status {
  running: boolean;
  port: number | null;
  deployed: Deployed[];
}

/** Everything Studio needs from its host app. */
export interface StudioApi {
  list(): Promise<TeamSummary[]>;
  load(id: string): Promise<string>;
  save(id: string, yaml: string): Promise<Problem[]>;
  create(name: string): Promise<string>;
  remove(id: string): Promise<void>;
  resources(): Promise<Resources>;
  createSkill(name: string, description: string, instructions: string): Promise<Skill>;
  getSkill(id: string): Promise<SkillFile>;
  updateSkill(id: string, description: string, instructions: string): Promise<Skill>;
  /** Names of the saved teams that use the skill. */
  skillUsage(id: string): Promise<string[]>;
  /** Delete the skill from disk and from every saved team. Returns the teams that changed. */
  deleteSkill(id: string): Promise<string[]>;
  /** Save a secret in the keychain as `name`; an empty value removes it. */
  setToken(name: string, value: string): Promise<void>;
  hasToken(name: string): Promise<boolean>;
  hasApiKey(): Promise<boolean>;
  setApiKey(key: string): Promise<void>;
  deploy(id: string): Promise<Deployed>;
  undeploy(id: string): Promise<void>;
  /** Ask for a folder and write the team, a runtime and a Dockerfile into it. Null when cancelled. */
  exportTeam(id: string, onStep?: (s: ExportStep) => void): Promise<Exported | null>;
  status(): Promise<Status>;
  openUrl(url: string): Promise<void>;
  importFile(): Promise<string | null>;
  exportFile(id: string): Promise<boolean>;
}

type Invoke = <T>(cmd: string, args?: Record<string, unknown>) => Promise<T>;
type Listen = <T>(event: string, handler: (e: { payload: T }) => void) => Promise<() => void>;

/** The API over Tauri `invoke` (both apps register the `studio_*` commands). */
export function tauriApi(invoke: Invoke, listen?: Listen): StudioApi {
  return {
    list: () => invoke("studio_list"),
    load: (id) => invoke("studio_load", { id }),
    save: (id, yaml) => invoke("studio_save", { id, yaml }),
    create: (name) => invoke("studio_create", { name }),
    remove: (id) => invoke("studio_delete", { id }),
    resources: () => invoke("studio_resources"),
    createSkill: (name, description, instructions) => invoke("studio_create_skill", { name, description, instructions }),
    getSkill: (id) => invoke("studio_get_skill", { id }),
    updateSkill: (id, description, instructions) => invoke("studio_update_skill", { id, description, instructions }),
    skillUsage: (id) => invoke("studio_skill_usage", { id }),
    deleteSkill: (id) => invoke("studio_delete_skill", { id }),
    setToken: (name, value) => invoke("studio_set_token", { name, value }),
    hasToken: (name) => invoke("studio_has_token", { name }),
    hasApiKey: () => invoke("studio_has_api_key"),
    setApiKey: (key) => invoke("studio_set_api_key", { key }),
    deploy: (id) => invoke("studio_deploy", { id }),
    undeploy: (id) => invoke("studio_undeploy", { id }),
    exportTeam: async (id, onStep) => {
      const stop = listen && onStep ? await listen<ExportStep>("studio-export-step", (e) => onStep(e.payload)) : null;
      try {
        return await invoke("studio_export_runnable", { id });
      } finally {
        stop?.();
      }
    },
    status: () => invoke("studio_status"),
    openUrl: (url) => invoke("studio_open_url", { url }),
    importFile: () => invoke("studio_import"),
    exportFile: (id) => invoke("studio_export", { id }),
  };
}

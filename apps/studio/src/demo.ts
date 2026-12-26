import type { StudioApi } from "sarvam-studio";

/** In-memory API for `pnpm dev` in a plain browser (no Tauri), to preview the UI. */
const SAMPLE = `version: 1
name: Support desk
description: Answers order and billing questions.
agents:
- id: lead
  kind: orchestrator
  name: Main orchestrator
  model: sarvam-105b
  prompt: Route each request to the right agent. Reply briefly.
  calls:
  - to: orders
    when: Orders and delivery
  - to: billing
    when: Refunds and payments
  at:
  - 296
  - 40
- id: orders
  kind: sub_orchestrator
  name: Orders desk
  model: sarvam-105b
  prompt: Handle order questions.
  calls:
  - to: tracking
    when: Where a parcel is
  at:
  - 96
  - 240
- id: billing
  kind: agent
  name: Billing
  model: sarvam-105b
  prompt: Answer billing questions using the billing tools.
  mcp:
  - server: stripe
    token: keychain:stripe-live
  skills:
  - refund-policy
  at:
  - 496
  - 240
- id: tracking
  kind: agent
  name: Parcel tracker
  model: sarvam-105b
  prompt: Look up parcels.
  mcp:
  - server: shipping
    url: https://mcp.shipping.example/mcp
  at:
  - 96
  - 440
`;

const BOOKING = `version: 1
name: Booking
agents:
- id: lead
  kind: orchestrator
  model: sarvam-105b
  prompt: Book and change appointments.
`;

export function demoApi(): StudioApi {
  const teams = new Map([
    ["support-desk", SAMPLE],
    ["booking", BOOKING],
  ]);
  const skills = new Map([["refund-policy", { description: "How refunds work", instructions: "Refunds within 30 days." }]]);
  const nameOf = (y: string) => /^name: (.+)$/m.exec(y)?.[1] ?? "";
  return {
    list: async () => [...teams.entries()].map(([id, y]) => ({ id, name: nameOf(y) || id, deployed: false })),
    load: async (id) => teams.get(id) ?? "",
    save: async (id, y) => (teams.set(id, y), []),
    create: async (name) => {
      const id = name.toLowerCase().replace(/[^a-z0-9]+/g, "-") || "team";
      teams.set(id, `version: 1\nname: ${name}\nagents:\n- id: lead\n  kind: orchestrator\n  model: sarvam-105b\n  prompt: ""\n`);
      return id;
    },
    remove: async (id) => void teams.delete(id),
    resources: async () => ({
      mcpServers: ["stripe", "shipping", "github"],
      skills: [...skills.entries()].map(([id, s]) => ({ id, name: id, description: s.description })),
      models: ["sarvam-105b", "sarvam-30b"],
    }),
    createSkill: async (name, description, instructions) => (skills.set(name, { description, instructions }), { id: name, name, description }),
    getSkill: async (id) => {
      const s = skills.get(id);
      if (!s) throw new Error(`there is no saved skill '${id}'`);
      return { id, ...s };
    },
    updateSkill: async (id, description, instructions) => (skills.set(id, { description, instructions }), { id, name: id, description }),
    skillUsage: async (id) => [...teams.values()].filter((y) => y.includes(`- ${id}\n`)).map(nameOf),
    deleteSkill: async (id) => {
      skills.delete(id);
      const changed: string[] = [];
      for (const [k, y] of teams) {
        if (y.includes(`- ${id}\n`)) {
          teams.set(k, y.replace(new RegExp(`\\n  skills:\\n  - ${id}\\n`), "\n"));
          changed.push(nameOf(y));
        }
      }
      return changed;
    },
    setToken: async () => {},
    hasToken: async () => true,
    hasApiKey: async () => true,
    setApiKey: async () => {},
    deploy: async (id) => ({ id, url: `http://127.0.0.1:47321/a/${id}/3f9c2a7e1b5d4c8a9e0f6b2d7c1a4e8f3f9c2a7e1b5d4c8a9e0f6b2d7c1a4e8f/` }),
    undeploy: async () => {},
    status: async () => ({ running: false, port: null, deployed: [] }),
    openUrl: async (u) => void window.open(u),
    importFile: async () => null,
    exportFile: async () => false,
    exportTeam: async () => null,
  };
}

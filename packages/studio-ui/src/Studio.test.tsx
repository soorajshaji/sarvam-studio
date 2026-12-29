import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import type { StudioApi } from "./api";
import { Studio } from "./Studio";
import { parseTeam } from "./team";

class RO {
  observe() {}
  unobserve() {}
  disconnect() {}
}
globalThis.ResizeObserver = RO as unknown as typeof ResizeObserver;

const YAML = `version: 1
name: Desk
agents:
- id: lead
  kind: orchestrator
  model: sarvam-105b
  prompt: Route.
- id: billing
  kind: agent
  model: sarvam-105b
  prompt: Bill.
`;

function fakeApi(yaml = YAML) {
  const saved: string[] = [];
  const tokens = new Map<string, string>();
  let skills = [{ id: "refund-policy", name: "refund-policy", description: "Refunds" }];
  const calls: string[] = [];
  const api: StudioApi = {
    list: async () => [
      { id: "desk", name: "Desk", deployed: false },
      { id: "booking", name: "Booking", deployed: false },
    ],
    load: async () => saved.at(-1) ?? yaml,
    save: async (_id, y) => (saved.push(y), []),
    create: async () => "x",
    remove: async () => {},
    resources: async () => ({ mcpServers: ["stripe"], skills, models: ["sarvam-105b"] }),
    createSkill: async (name, description) => ({ id: name, name, description }),
    getSkill: async (id) => ({ id, description: "Refunds", instructions: "30 days." }),
    updateSkill: async (id, description, instructions) => (calls.push(`update ${id} ${description} ${instructions}`), { id, name: id, description }),
    skillUsage: async () => ["Desk", "Front"],
    deleteSkill: async (id) => {
      calls.push(`delete ${id}`);
      skills = skills.filter((s) => s.id !== id);
      return ["Desk"];
    },
    setToken: async (name, value) => void tokens.set(name, value),
    hasToken: async (name) => tokens.has(name),
    hasApiKey: async () => true,
    setApiKey: async () => {},
    deploy: async () => ({ id: "desk", url: "http://127.0.0.1:1/a/desk/k/" }),
    undeploy: async () => {},
    exportTeam: async () => ({ path: "C:/exports/desk", notes: [] }),
    status: async () => ({ running: false, port: null, deployed: [] }),
    openUrl: async () => {},
    importFile: async () => null,
    exportFile: async () => false,
  };
  return { api, saved, tokens, calls };
}

const saves = (saved: string[], text: string) => waitFor(() => expect(saved.at(-1)).toContain(text), { timeout: 2000 });

test("canvas edits save, and a server can be added by URL", async () => {
  const { api, saved } = fakeApi();
  render(<Studio api={api} />);
  const billing = () => screen.getByLabelText("Agent billing").querySelector(".studio-node")!;
  await screen.findByLabelText("Orchestrator lead");
  // Not connected to the orchestrator yet, so it is marked.
  expect(billing().querySelector("[aria-label='Has a problem']")).not.toBeNull();
  expect(screen.queryByText(/YAML/)).toBeNull();

  fireEvent.click(screen.getByRole("button", { name: /^Sub-orchestrator/ }));
  await saves(saved, "kind: sub_orchestrator");

  fireEvent.click(screen.getByRole("button", { name: "Server by URL" }));
  fireEvent.change(screen.getByLabelText("Server URL"), { target: { value: "http://example.com/mcp" } });
  expect(screen.getByText(/Use https/)).toBeInTheDocument();
  fireEvent.change(screen.getByLabelText("Server URL"), { target: { value: "https://mcp.notion.com/mcp" } });
  fireEvent.click(screen.getByRole("button", { name: "Add server" }));
  await saves(saved, "url: https://mcp.notion.com/mcp");
});

test("a server can be added with a token and a header kept in the keychain", async () => {
  const { api, saved, tokens } = fakeApi();
  render(<Studio api={api} />);
  fireEvent.click(await screen.findByLabelText("Agent billing"));
  fireEvent.click(await screen.findByRole("button", { name: "Server by URL" }));
  fireEvent.change(screen.getByLabelText("Server URL"), { target: { value: "https://mcp.crm.example/mcp" } });
  fireEvent.change(screen.getByLabelText("Server name"), { target: { value: "crm" } });
  fireEvent.change(screen.getByLabelText("Server token"), { target: { value: "tok-1" } });
  fireEvent.click(screen.getByRole("button", { name: "Add a header" }));
  fireEvent.change(screen.getByLabelText("Header 1 name"), { target: { value: "Host" } });
  fireEvent.change(screen.getByLabelText("Header 1 value"), { target: { value: "v" } });
  expect(screen.getByText(/can't set the header 'Host'/)).toBeInTheDocument();
  fireEvent.change(screen.getByLabelText("Header 1 name"), { target: { value: "X-API-Key" } });
  fireEvent.click(screen.getByRole("button", { name: "Add server" }));
  await saves(saved, "X-API-Key: keychain:crm-x-api-key");
  expect(saved.at(-1)).toContain("token: keychain:crm");
  expect(tokens.get("crm")).toBe("tok-1");
  expect(tokens.get("crm-x-api-key")).toBe("v");
  expect(saved.at(-1)).not.toContain("tok-1");
});

test("an agent can hand work to a linked team, which shows its project's name", async () => {
  const { api, saved } = fakeApi();
  render(<Studio api={api} />);
  await screen.findByLabelText("Orchestrator lead");
  fireEvent.click(screen.getByRole("button", { name: /^Linked team/ }));
  fireEvent.change(await screen.findByLabelText("Linked project"), { target: { value: "booking" } });
  await saves(saved, "team: booking");
  expect(saved.at(-1)).toContain("kind: team");
  expect(saved.at(-1)).toContain("name: Booking");
  const card = screen.getByLabelText("Linked team Booking");
  expect(within(card).getByText("Booking")).toBeInTheDocument();
  expect(within(card).getByText("Linked team · in Studio")).toBeInTheDocument();
  // The open team is not offered, so it can't link to itself.
  expect(within(screen.getByLabelText("Linked project")).queryByRole("option", { name: "Desk" })).toBeNull();

  fireEvent.change(screen.getByLabelText("Linked team URL"), { target: { value: "https://booking.example.com" } });
  await saves(saved, "url: https://booking.example.com");
  expect(screen.getByText(/booking.example.com\/invocations/)).toBeInTheDocument();

  // An agent connects to it like any other node.
  fireEvent.click(screen.getByLabelText("Agent billing"));
  fireEvent.change(await screen.findByLabelText("Connect an agent"), { target: { value: "linked" } });
  await saves(saved, "- to: linked");
});

test("a linked team whose project is gone is marked", async () => {
  const yaml = `${YAML}- id: gone
  kind: team
  name: Old
  link:
    team: old-project
`;
  const { api } = fakeApi(yaml);
  render(<Studio api={api} />);
  expect(await screen.findByText("Linked project is missing")).toBeInTheDocument();
});

test("a new team is named in Studio's own form, not a browser prompt", async () => {
  const { api } = fakeApi();
  const created: string[] = [];
  api.create = async (name) => (created.push(name), "booking");
  const prompt = vi.spyOn(window, "prompt");
  render(<Studio api={api} />);
  await screen.findByLabelText("Orchestrator lead");
  fireEvent.click(screen.getByRole("button", { name: "New team" }));
  const form = screen.getByRole("dialog", { name: "New team" });
  const create = within(form).getByRole("button", { name: "Create team" });
  expect(create).toBeDisabled();
  fireEvent.keyDown(window, { key: "Escape" });
  expect(screen.queryByRole("dialog", { name: "New team" })).toBeNull();

  fireEvent.click(screen.getByRole("button", { name: "New team" }));
  fireEvent.change(screen.getByLabelText("Team name"), { target: { value: "  Pricing " } });
  fireEvent.click(screen.getByRole("button", { name: "Create team" }));
  await waitFor(() => expect(created).toEqual(["Pricing"]));
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "New team" })).toBeNull());
  expect(prompt).not.toHaveBeenCalled();
  prompt.mockRestore();
});

test("the standalone app's settings switch the theme and save the API key", async () => {
  const { api } = fakeApi();
  const keys: string[] = [];
  let hasKey = false;
  api.hasApiKey = async () => hasKey;
  api.setApiKey = async (k) => {
    if (k === "bad") throw new Error("Sarvam didn't accept the key");
    keys.push(k);
    hasKey = true;
  };
  localStorage.clear();
  render(<Studio api={api} settings />);
  await screen.findByLabelText("Orchestrator lead");
  fireEvent.click(screen.getByRole("button", { name: "Settings" }));
  const panel = screen.getByRole("complementary", { name: "Settings" });
  expect(await within(panel).findByText(/Not set/)).toBeInTheDocument();

  fireEvent.click(within(panel).getByRole("radio", { name: "Light" }));
  expect(document.documentElement.dataset.theme).toBe("light");
  expect(localStorage.getItem("sarvam-studio.theme")).toBe("light");
  fireEvent.click(within(panel).getByRole("radio", { name: "Dark" }));
  expect(document.documentElement.dataset.theme).toBe("dark");
  expect(within(panel).getByRole("radio", { name: "Dark" })).toHaveAttribute("aria-checked", "true");

  const input = within(panel).getByLabelText("Sarvam API key");
  fireEvent.change(input, { target: { value: "bad" } });
  fireEvent.click(within(panel).getByRole("button", { name: "Save key" }));
  expect(await within(panel).findByText(/didn't accept/)).toBeInTheDocument();
  fireEvent.change(input, { target: { value: "  sk-good  " } });
  fireEvent.click(within(panel).getByRole("button", { name: "Save key" }));
  expect(await within(panel).findByText(/Saved in this computer's keychain/)).toBeInTheDocument();
  expect(keys).toEqual(["sk-good"]);
});

test("without the settings prop, Studio leaves the host's theme alone", async () => {
  const { api } = fakeApi();
  localStorage.setItem("sarvam-studio.theme", "light");
  document.documentElement.dataset.theme = "dark";
  render(<Studio api={api} />);
  await screen.findByLabelText("Orchestrator lead");
  expect(screen.queryByRole("button", { name: "Settings" })).toBeNull();
  expect(document.documentElement.dataset.theme).toBe("dark");
});

test("saved skills can be edited and deleted", async () => {
  const yaml = YAML.replace("  prompt: Bill.\n", "  prompt: Bill.\n  skills:\n  - refund-policy\n");
  const { api, saved, calls } = fakeApi(yaml);
  render(<Studio api={api} />);
  fireEvent.click(await screen.findByLabelText("Agent billing"));
  fireEvent.click(await screen.findByRole("button", { name: "Edit skill refund-policy" }));
  const form = await screen.findByRole("form", { name: "Edit skill refund-policy" });
  await waitFor(() => expect(within(form).getByLabelText("Instructions")).toHaveValue("30 days."));
  expect(within(form).getByLabelText("Skill name")).toHaveAttribute("readonly");
  fireEvent.change(within(form).getByLabelText("Instructions"), { target: { value: "14 days." } });
  fireEvent.click(within(form).getByRole("button", { name: "Save skill" }));
  await waitFor(() => expect(calls).toContain("update refund-policy Refunds 14 days."));

  const confirm = vi.spyOn(window, "confirm").mockReturnValue(true);
  fireEvent.click(screen.getByRole("button", { name: "Manage saved skills" }));
  fireEvent.click(screen.getByRole("button", { name: "Delete saved skill refund-policy" }));
  await waitFor(() => expect(calls).toContain("delete refund-policy"));
  expect(confirm.mock.calls[0][0]).toMatch(/used by Desk, Front/);
  await saves(saved, "prompt: Bill.");
  expect(saved.at(-1)).not.toContain("refund-policy");
  await waitFor(() => expect(screen.queryByRole("button", { name: "Edit skill refund-policy" })).toBeNull());
  confirm.mockRestore();
});

test("cards added one after another do not land on top of each other", async () => {
  const { api, saved } = fakeApi();
  render(<Studio api={api} />);
  await screen.findByLabelText("Orchestrator lead");
  const add = within(screen.getByRole("toolbar", { name: "Add to the team" }));
  for (let i = 0; i < 3; i++) fireEvent.click(add.getByRole("button", { name: /^Agent/ }));
  await waitFor(() => expect(parseTeam(saved.at(-1) ?? "").team?.agents.length).toBe(5), { timeout: 2000 });
  const spots = (parseTeam(saved.at(-1)!).team?.agents ?? []).filter((a) => a.id.startsWith("agent-")).map((a) => a.at!.join(","));
  expect(spots).toHaveLength(3);
  expect(new Set(spots).size).toBe(3);
});
test("deleting a card that holds instructions asks first, and Backspace alone does not delete it", async () => {
  const { api, saved } = fakeApi();
  const confirm = vi.spyOn(window, "confirm").mockReturnValue(false);
  render(<Studio api={api} />);
  const card = await screen.findByLabelText("Agent billing");
  fireEvent.click(card.querySelector(".studio-node")!);
  // Backspace used to delete the selected card at once.
  fireEvent.keyDown(document.body, { key: "Backspace", code: "Backspace" });
  await new Promise((r) => setTimeout(r, 150));
  expect(confirm).not.toHaveBeenCalled();
  expect(screen.getByLabelText("Agent billing")).toBeInTheDocument();
  // Delete asks. Saying no keeps the card.
  fireEvent.keyDown(document.body, { key: "Delete", code: "Delete" });
  await waitFor(() => expect(confirm).toHaveBeenCalledTimes(1));
  expect(confirm.mock.calls[0][0]).toMatch(/Delete "billing".*cannot be undone/);
  expect(screen.getByLabelText("Agent billing")).toBeInTheDocument();
  expect(saved.length).toBe(0); // nothing was saved: the card is untouched
  // Saying yes deletes it.
  confirm.mockReturnValue(true);
  fireEvent.keyDown(document.body, { key: "Delete", code: "Delete" });
  await waitFor(() => expect(screen.queryByLabelText("Agent billing")).toBeNull());
  await saves(saved, "id: lead");
  expect(saved.at(-1)).not.toContain("id: billing");
  confirm.mockRestore();
});

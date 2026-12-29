import { cannotConnect, freeSpot, hasContent, parseTeam, teamToYaml, updateAgent, validMcpUrl, type Agent, type Team } from "./team";

const YAML = `version: 1
name: Support desk
agents:
- id: lead
  kind: orchestrator
  model: sarvam-105b
  prompt: Route each request.
  calls:
  - to: billing
    when: Money questions.
- id: billing
  kind: agent
  model: sarvam-105b
  prompt: Answer billing questions.
  mcp:
  - server: stripe
    token: keychain:stripe-live
  skills:
  - refund-policy
  at:
  - 120
  - 40
- id: notes
  kind: agent
  model: sarvam-105b
  prompt: ""
`;

const team = (text = YAML) => parseTeam(text).team as Team;

test("save then reload keeps everything", () => {
  const t = team();
  const again = parseTeam(teamToYaml(t));
  expect(again.team).toEqual(t);
  expect(teamToYaml(again.team!)).toBe(teamToYaml(t));
  expect(t.agents[1].mcp[0].token).toBe("keychain:stripe-live");
});

test("threads that break team rules are refused", () => {
  const t = team();
  expect(cannotConnect(t, "billing", "notes")).toBeNull();
  expect(cannotConnect(t, "lead", "lead")).toMatch(/itself/);
  expect(cannotConnect(t, "lead", "billing")).toMatch(/already connected/);
  expect(cannotConnect(t, "notes", "lead")).toMatch(/Nobody calls the orchestrator/);
  expect(cannotConnect(t, "lead", "notes")).toBeNull();
  // billing > notes, then notes > billing would be a loop.
  const chained = updateAgent(t, "billing", { calls: [{ to: "notes", when: "" }] });
  expect(cannotConnect(chained, "notes", "billing")).toMatch(/already called|loop/);
});

test("agents may hand work on, and the problem points at its line", () => {
  const withCall = YAML.replace("kind: agent\n  model: sarvam-105b\n  prompt: Answer", "kind: agent\n  model: sarvam-105b\n  calls:\n  - to: notes\n  prompt: Answer");
  expect(real(withCall)).toEqual([]);
  const { problems } = parseTeam(withCall.replace("  - to: notes\n", "  - to: ghost\n"));
  expect(problems.find((p) => p.message.includes("unknown agent 'ghost'"))?.line).toBe(11);
  const syntax = parseTeam("version: 1\nname: [\n");
  expect(syntax.team).toBeNull();
  expect(syntax.problems[0].line).toBeGreaterThan(0);
  expect(parseTeam(YAML.replace("keychain:stripe-live", "sk_live_x")).problems[0].message).toMatch(/never the token/);
});

test("remote MCP servers need a safe URL", () => {
  expect(validMcpUrl("https://mcp.example.com/mcp")).toBe(true);
  expect(validMcpUrl("http://localhost:3000/mcp")).toBe(true);
  expect(validMcpUrl("http://localhost.evil.com")).toBe(false);
  expect(validMcpUrl("http://example.com/mcp")).toBe(false);
  const bad = parseTeam(YAML.replace("- server: stripe", "- server: stripe\n    url: http://example.com/mcp"));
  expect(bad.problems.some((p) => p.message.includes("MCP url"))).toBe(true);
});

const LINKED = YAML.replace("  calls:\n  - to: billing\n    when: Money questions.\n", "  calls:\n  - to: billing\n    when: Money questions.\n  - to: booking\n    when: Bookings.\n") +
  `- id: booking
  kind: team
  name: Booking
  link:
    team: booking
    url: https://booking.example.com
    token: keychain:booking
`;

/** Problems other than the sample's unconnected `notes`. */
const real = (y: string) => parseTeam(y).problems.filter((p) => !p.message.includes("'notes'"));

test("linked teams round-trip and follow their rules", () => {
  const t = team(LINKED);
  expect(real(LINKED)).toEqual([]);
  expect(t.agents[3].link).toEqual({ team: "booking", url: "https://booking.example.com", token: "keychain:booking" });
  const yaml = teamToYaml(t);
  expect(yaml).not.toMatch(/id: booking\n {2}kind: team\n {2}name: Booking\n {2}model/);
  expect(parseTeam(yaml).team).toEqual(t);
  expect(cannotConnect(t, "booking", "notes")).toMatch(/linked team/i);
  expect(cannotConnect(t, "notes", "booking")).toMatch(/already called/);

  const msgs = (y: string) => parseTeam(y).problems.map((p) => p.message).join("\n");
  expect(msgs(LINKED.replace("    team: booking\n", "    team: ''\n"))).toMatch(/needs a Studio project/);
  expect(msgs(LINKED.replace("https://booking.example.com", "http://booking.example.com"))).toMatch(/linked team 'booking': url/);
  expect(msgs(LINKED.replace("keychain:booking", "secret"))).toMatch(/never the token itself/);
  expect(msgs(LINKED.replace("  link:\n", "  skills:\n  - x\n  link:\n"))).toMatch(/can't have calls/);
});

test("MCP headers must be keychain refs on a URL server", () => {
  const base = YAML.replace("    token: keychain:stripe-live\n", "    url: https://s.example/mcp\n    headers:\n      X-Api-Key: keychain:k\n");
  expect(real(base)).toEqual([]);
  const msgs = (y: string) => parseTeam(y).problems.map((p) => p.message).join("\n");
  expect(msgs(base.replace("keychain:k", "plain"))).toMatch(/never the value itself/);
  expect(msgs(base.replace("    url: https://s.example/mcp\n", ""))).toMatch(/headers but no url/);
  expect(msgs(base.replace("X-Api-Key", "Host"))).toMatch(/can't set the header 'Host'/);
  expect(teamToYaml(team(base))).toContain("X-Api-Key: keychain:k");
});

const card = (id: string, at?: [number, number], extra: Partial<Agent> = {}): Agent => ({ id, kind: "agent", model: "m", prompt: "", calls: [], mcp: [], skills: [], at, ...extra });
const withCards = (...agents: Agent[]): Team => ({ version: 1, name: "T", agents });
test("freeSpot uses the wanted spot when nothing is there", () => {
  expect(freeSpot(withCards(card("a", [1000, 1000])), 200, 200)).toEqual([200, 200]);
});
test("freeSpot moves a new card off one that is already there, so cards never stack", () => {
  const t = withCards(card("a", [200, 200]));
  const spot = freeSpot(t, 200, 200);
  expect(spot).not.toEqual([200, 200]);
  // Adding card after card never returns the same spot twice.
  const seen = new Set<string>();
  let team = withCards(card("a", [200, 200]));
  for (let i = 0; i < 12; i++) {
    const s = freeSpot(team, 200, 200);
    expect(seen.has(String(s))).toBe(false);
    seen.add(String(s));
    team = { ...team, agents: [...team.agents, card(`n${i}`, s)] };
  }
});
test("freeSpot also avoids cards that have no saved position (the canvas gives them a default one)", () => {
  const t = withCards(card("lead", undefined, { kind: "orchestrator" }), card("b"));
  // lead sits at (0, 0) and b at (280, 160) by default.
  expect(freeSpot(t, 0, 0)).not.toEqual([0, 0]);
  expect(freeSpot(t, 280, 160)).not.toEqual([280, 160]);
});
test("freeSpot snaps to the 8 px grid", () => {
  const [x, y] = freeSpot(withCards(), 203, 197);
  expect(x % 8).toBe(0);
  expect(y % 8).toBe(0);
});
test("hasContent is true for a card with instructions, connections, tools or skills, false for an empty one", () => {
  expect(hasContent(card("a"))).toBe(false);
  expect(hasContent(card("a", undefined, { prompt: "   " }))).toBe(false);
  expect(hasContent(card("a", undefined, { prompt: "Bill." }))).toBe(true);
  expect(hasContent(card("a", undefined, { calls: [{ to: "b", when: "" }] }))).toBe(true);
  expect(hasContent(card("a", undefined, { mcp: [{ server: "s" }] as Agent["mcp"] }))).toBe(true);
  expect(hasContent(card("a", undefined, { skills: ["x"] }))).toBe(true);
});

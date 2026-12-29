import { cannotConnect, parseTeam, teamToYaml, updateAgent, validMcpUrl, type Team } from "./team";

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

const CHAT_YAML = `version: 1
name: Support desk
chat:
  languages:
  - en-IN
  - hi-IN
  voice:
    input: true
    output: true
    speaker: anushka
agents:
- id: lead
  kind: orchestrator
  model: sarvam-105b
  prompt: Reply briefly.
`;
test("chat settings load and write back exactly as the Rust side does", () => {
  const { team, problems } = parseTeam(CHAT_YAML);
  expect(problems).toEqual([]);
  expect(team?.chat).toEqual({ languages: ["en-IN", "hi-IN"], voice: { input: true, output: true, speaker: "anushka" } });
  expect(teamToYaml(team as Team)).toBe(CHAT_YAML);
});
test("a team without chat settings writes none", () => {
  const { team } = parseTeam(YAML);
  expect(team?.chat).toBeUndefined();
  expect(teamToYaml(team as Team)).not.toContain("chat");
});
test("bad chat settings say why", () => {
  const msgs = (y: string) => parseTeam(y).problems.map((p) => p.message);
  expect(msgs(CHAT_YAML.replace("- hi-IN", "- fr-FR")).join()).toContain("'fr-FR' isn't supported");
  expect(msgs(CHAT_YAML.replace("- hi-IN", "- en-IN")).join()).toContain("listed twice");
  expect(msgs(CHAT_YAML.replace("anushka", "Anu Shka")).join()).toContain("speaker");
  expect(msgs(CHAT_YAML.replace("output: true", "output: false")).join()).toContain("voice output is off");
});
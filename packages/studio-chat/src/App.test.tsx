import { act, render, screen, waitFor } from "@testing-library/react";
import { App } from "./main";

class RO {
  observe() {}
  unobserve() {}
  disconnect() {}
}
globalThis.ResizeObserver ??= RO as unknown as typeof ResizeObserver;
Element.prototype.scrollTo ??= () => {};

const surface = [
  { version: "v0.9", createSurface: { surfaceId: "s1", catalogId: "https://a2ui.org/specification/v0_9/basic_catalog.json" } },
  {
    version: "v0.9",
    updateComponents: {
      surfaceId: "s1",
      components: [
        { id: "root", component: "Card", child: "t" },
        { id: "t", component: "Text", text: { path: "/total" } },
      ],
    },
  },
  { version: "v0.9", updateDataModel: { surfaceId: "s1", path: "/", value: { total: "Refund approved: $42" } } },
];

/** A server that answers like sarvam-studio: AG-UI events, with one A2UI surface. */
function sse() {
  const events = [
    { type: "RUN_STARTED", threadId: "t", runId: "r" },
    { type: "TEXT_MESSAGE_START", messageId: "m1", role: "assistant" },
    { type: "TEXT_MESSAGE_CONTENT", messageId: "m1", delta: "Here is your refund." },
    { type: "TEXT_MESSAGE_END", messageId: "m1" },
    { type: "ACTIVITY_SNAPSHOT", messageId: "a2ui-surface-s1", activityType: "a2ui-surface", replace: true, content: { a2ui_operations: surface } },
    { type: "RUN_FINISHED", threadId: "t", runId: "r" },
  ];
  return events.map((e) => `data: ${JSON.stringify(e)}\n\n`).join("");
}

test("tells the user when the team can't be loaded", async () => {
  globalThis.fetch = (async () => new Response("no", { status: 403 })) as typeof fetch;
  render(<App base="http://127.0.0.1:4000/a/desk/wrong/" />);
  expect(await screen.findByRole("alert")).toHaveTextContent("Can't load this team");
  expect(screen.getByRole("heading", { name: "Chat" })).toBeInTheDocument();
}, 30000);

test("shows the team and renders A2UI from the agent", async () => {
  globalThis.fetch = (async (url: string | URL) => {
    const u = String(url);
    if (u.endsWith("/info")) return new Response(JSON.stringify({ name: "Support desk" }), { headers: { "content-type": "application/json" } });
    return new Response(sse(), { headers: { "content-type": "text/event-stream" } });
  }) as typeof fetch;

  render(<App base="http://127.0.0.1:4000/a/desk/key/" />);
  expect(await screen.findByRole("heading", { name: "Support desk" })).toBeInTheDocument();

  const input = await screen.findByRole("textbox");
  await act(async () => {
    (input as HTMLTextAreaElement).focus();
  });
  const { default: userEvent } = await import("@testing-library/user-event");
  await userEvent.type(input, "refund please{Enter}");
  await waitFor(() => expect(screen.getByText("Here is your refund.")).toBeInTheDocument(), { timeout: 5000 });
  await waitFor(() => expect(screen.getByText("Refund approved: $42")).toBeInTheDocument(), { timeout: 5000 });
}, 30000);

test("sends the chosen language with the run and speaks a reply on request", async () => {
  const runs: Headers[] = [];
  const spoken: unknown[] = [];
  const info = { name: "Desk", chat: { languages: [{ code: "en-IN", name: "English" }, { code: "hi-IN", name: "Hindi" }], voice: { output: true } } };
  globalThis.fetch = (async (url: string | URL, init?: RequestInit) => {
    const u = String(url);
    if (u.endsWith("/info")) return new Response(JSON.stringify(info), { headers: { "content-type": "application/json" } });
    if (u.endsWith("/tts")) {
      spoken.push(JSON.parse(String(init?.body)));
      return new Response(JSON.stringify({ audio: ["QUJD"], format: "wav" }), { headers: { "content-type": "application/json" } });
    }
    runs.push(new Headers(init?.headers));
    return new Response(sse(), { headers: { "content-type": "text/event-stream" } });
  }) as typeof fetch;
  const played: string[] = [];
  URL.createObjectURL = () => "blob:test";
  URL.revokeObjectURL = () => {};
  globalThis.Audio = class {
    onended: (() => void) | null = null;
    onerror: (() => void) | null = null;
    constructor(public src: string) {}
    pause() {}
    play() {
      played.push(this.src);
      queueMicrotask(() => this.onended?.());
      return Promise.resolve();
    }
  } as unknown as typeof Audio;
  const { default: userEvent } = await import("@testing-library/user-event");
  render(<App base="http://127.0.0.1:4000/a/desk/key/" />);
  await userEvent.selectOptions(await screen.findByRole("combobox", { name: "Language" }), "hi-IN");
  const input = await screen.findByRole("textbox");
  await act(async () => {
    (input as HTMLTextAreaElement).focus();
  });
  await userEvent.type(input, "refund please{Enter}");
  await waitFor(() => expect(screen.getByText("Here is your refund.")).toBeInTheDocument(), { timeout: 5000 });
  expect(runs.length).toBeGreaterThan(0);
  expect(runs[0].get("x-chat-language")).toBe("hi-IN");
  await userEvent.click(await screen.findByRole("button", { name: /read aloud/i }));
  await waitFor(() => expect(played).toEqual(["blob:test"]), { timeout: 5000 });
  expect(spoken).toEqual([{ text: "Here is your refund.", language: "hi-IN" }]);
}, 30000);

test("a team without voice settings shows no language picker and no language header", async () => {
  const runs: Headers[] = [];
  globalThis.fetch = (async (url: string | URL, init?: RequestInit) => {
    if (String(url).endsWith("/info")) return new Response(JSON.stringify({ name: "Plain", chat: null }), { headers: { "content-type": "application/json" } });
    runs.push(new Headers(init?.headers));
    return new Response(sse(), { headers: { "content-type": "text/event-stream" } });
  }) as typeof fetch;
  const { default: userEvent } = await import("@testing-library/user-event");
  render(<App base="http://127.0.0.1:4000/a/desk/key/" />);
  expect(await screen.findByRole("heading", { name: "Plain" })).toBeInTheDocument();
  expect(screen.queryByRole("combobox", { name: "Language" })).not.toBeInTheDocument();
  const input = await screen.findByRole("textbox");
  await act(async () => {
    (input as HTMLTextAreaElement).focus();
  });
  await userEvent.type(input, "hello{Enter}");
  await waitFor(() => expect(screen.getByText("Here is your refund.")).toBeInTheDocument(), { timeout: 5000 });
  expect(runs[0].has("x-chat-language")).toBe(false);
  expect(screen.queryByRole("button", { name: /read aloud/i })).not.toBeInTheDocument();
}, 30000);
test("the microphone shows only for a team that listens", async () => {
  const withInfo = (voice: { input: boolean; output: boolean }) => {
    globalThis.fetch = (async (url: string | URL) => {
      if (String(url).endsWith("/info")) {
        return new Response(JSON.stringify({ name: "Desk", chat: { languages: [{ code: "en-IN", name: "English" }], voice } }), { headers: { "content-type": "application/json" } });
      }
      return new Response(sse(), { headers: { "content-type": "text/event-stream" } });
    }) as typeof fetch;
  };
  withInfo({ input: true, output: false });
  const listening = render(<App base="http://127.0.0.1:4000/a/desk/key/" />);
  expect(await screen.findByRole("button", { name: "Speak a message" })).toBeInTheDocument();
  listening.unmount();
  withInfo({ input: false, output: true });
  render(<App base="http://127.0.0.1:4000/a/desk/key/" />);
  expect(await screen.findByRole("heading", { name: "Desk" })).toBeInTheDocument();
  await screen.findByRole("textbox");
  expect(screen.queryByRole("button", { name: "Speak a message" })).not.toBeInTheDocument();
}, 30000);
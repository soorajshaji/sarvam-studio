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

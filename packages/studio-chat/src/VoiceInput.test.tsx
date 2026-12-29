import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { VOICE_LABELS, VoiceContext, VoiceInput, type VoiceInputContext } from "./VoiceInput";

// CopilotKit's composer, reduced to the buttons and callbacks this wrapper relies on.
vi.mock("@copilotkit/react-core/v2", () => ({
  CopilotChatInput: (p: {
    mode?: string;
    onStartTranscribe?: () => void;
    onCancelTranscribe?: () => void;
    onFinishTranscribe?: () => void;
    onFinishTranscribeWithAudio?: (b: Blob) => Promise<void>;
  }) => (
    <div data-testid="input" data-mode={p.mode}>
      <button aria-label="Speak a message" onClick={p.onStartTranscribe} />
      <button aria-label="Cancel recording" onClick={p.onCancelTranscribe} />
      <button
        aria-label="Use recording"
        onClick={async () => {
          await p.onFinishTranscribeWithAudio?.(new Blob(["x"], { type: "audio/webm" }));
          p.onFinishTranscribe?.();
        }}
      />
    </div>
  ),
}));

const mode = () => screen.getByTestId("input").getAttribute("data-mode");
function microphone(result: "ok" | "blocked" | "missing") {
  const stop = vi.fn();
  Object.defineProperty(navigator, "mediaDevices", {
    configurable: true,
    value: {
      getUserMedia: async () => {
        if (result === "blocked") throw Object.assign(new Error("no"), { name: "NotAllowedError" });
        if (result === "missing") throw Object.assign(new Error("no"), { name: "NotFoundError" });
        return { getTracks: () => [{ stop }] };
      },
    },
  });
  globalThis.MediaRecorder = class {} as unknown as typeof MediaRecorder;
  return stop;
}
function setup(overrides: Partial<VoiceInputContext> = {}) {
  const ctx: VoiceInputContext = { base: "http://127.0.0.1:4000/a/desk/key/", notify: vi.fn(), heard: vi.fn(), ...overrides };
  const onChange = vi.fn();
  render(
    <VoiceContext.Provider value={ctx}>
      <VoiceInput value="typed" onChange={onChange} />
    </VoiceContext.Provider>,
  );
  return { ctx, onChange };
}
const start = async () => {
  await act(async () => {
    fireEvent.click(screen.getByRole("button", { name: "Speak a message" }));
  });
};
const finish = async () => {
  await act(async () => {
    fireEvent.click(screen.getByRole("button", { name: "Use recording" }));
  });
};
function stt(response: Response) {
  const calls: { url: string; type: string | null }[] = [];
  globalThis.fetch = (async (url: URL, init: RequestInit) => {
    calls.push({ url: String(url), type: new Headers(init.headers).get("content-type") });
    return response.clone();
  }) as typeof fetch;
  return calls;
}
afterEach(() => vi.useRealTimers());

test("the button names match the ones the wrapper looks for", () => {
  expect(VOICE_LABELS).toEqual({
    chatInputToolbarStartTranscribeButtonLabel: "Speak a message",
    chatInputToolbarCancelTranscribeButtonLabel: "Cancel recording",
    chatInputToolbarFinishTranscribeButtonLabel: "Use recording",
  });
});
test("what is said is added to what was typed, and the language heard is passed on", async () => {
  microphone("ok");
  const calls = stt(new Response(JSON.stringify({ text: "namaste", language: "hi-IN" }), { status: 200 }));
  const { ctx, onChange } = setup();
  expect(mode()).toBe("input");
  await start();
  expect(mode()).toBe("transcribe");
  await finish();
  await waitFor(() => expect(onChange).toHaveBeenCalledWith("typed namaste"));
  expect(calls).toEqual([{ url: "http://127.0.0.1:4000/a/desk/key/stt", type: "audio/webm" }]);
  expect(ctx.heard).toHaveBeenCalledWith("hi-IN");
  expect(ctx.notify).toHaveBeenLastCalledWith(null);
  await waitFor(() => expect(mode()).toBe("input"));
});
test("the microphone is released after the permission check", async () => {
  const stop = microphone("ok");
  setup();
  await start();
  expect(stop).toHaveBeenCalled();
});
test("a blocked microphone is explained and nothing is recorded", async () => {
  microphone("blocked");
  const { ctx } = setup();
  await start();
  expect(ctx.notify).toHaveBeenLastCalledWith(expect.stringContaining("blocked"));
  expect(mode()).toBe("input");
});
test("a missing microphone is explained", async () => {
  microphone("missing");
  const { ctx } = setup();
  await start();
  expect(ctx.notify).toHaveBeenLastCalledWith("No microphone was found.");
  expect(mode()).toBe("input");
});
test("a browser that can't record is told so", async () => {
  Object.defineProperty(navigator, "mediaDevices", { configurable: true, value: undefined });
  const { ctx } = setup();
  await start();
  expect(ctx.notify).toHaveBeenLastCalledWith(expect.stringContaining("can record"));
  expect(mode()).toBe("input");
});
test("the server's reason is shown and the box is left alone", async () => {
  microphone("ok");
  stt(new Response(JSON.stringify({ error: "nothing was heard; try again closer to the microphone" }), { status: 422 }));
  const { ctx, onChange } = setup();
  await start();
  await finish();
  await waitFor(() => expect(ctx.notify).toHaveBeenLastCalledWith(expect.stringContaining("nothing was heard")));
  expect(onChange).not.toHaveBeenCalled();
  expect(ctx.heard).not.toHaveBeenCalled();
  await waitFor(() => expect(mode()).toBe("input"));
});
test("a language that isn't reported leaves the picker alone", async () => {
  microphone("ok");
  stt(new Response(JSON.stringify({ text: "hello", language: null }), { status: 200 }));
  const { ctx, onChange } = setup();
  await start();
  await finish();
  await waitFor(() => expect(onChange).toHaveBeenCalledWith("typed hello"));
  expect(ctx.heard).not.toHaveBeenCalled();
});
test("cancelling goes back to typing without sending anything", async () => {
  microphone("ok");
  const calls = stt(new Response("{}", { status: 200 }));
  setup();
  await start();
  fireEvent.click(screen.getByRole("button", { name: "Cancel recording" }));
  expect(mode()).toBe("input");
  expect(calls).toEqual([]);
});
test("the recording ends by itself after 30 seconds", async () => {
  microphone("ok");
  vi.useFakeTimers();
  const calls = stt(new Response(JSON.stringify({ text: "late", language: null }), { status: 200 }));
  const { onChange } = setup();
  await start();
  await act(async () => {
    vi.advanceTimersByTime(29_000);
  });
  expect(calls).toEqual([]);
  await act(async () => {
    vi.advanceTimersByTime(1_500);
  });
  vi.useRealTimers();
  await waitFor(() => expect(onChange).toHaveBeenCalledWith("typed late"));
  expect(calls).toHaveLength(1);
});

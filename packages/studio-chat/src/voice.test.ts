import { joinText, pickLanguage, saveLanguage, savedLanguage, speak, transcribe } from "./voice";

const LANGS = [
  { code: "en-IN", name: "English" },
  { code: "hi-IN", name: "Hindi" },
];
afterEach(() => localStorage.clear());

test("the saved language is used only if the team offers it", () => {
  expect(pickLanguage(LANGS, "hi-IN")).toBe("hi-IN");
  expect(pickLanguage(LANGS, "ta-IN")).toBe("en-IN");
  expect(pickLanguage(LANGS, null)).toBe("en-IN");
  expect(pickLanguage([], "hi-IN")).toBeNull();
});
test("the chosen language is remembered", () => {
  expect(savedLanguage()).toBeNull();
  saveLanguage("hi-IN");
  expect(savedLanguage()).toBe("hi-IN");
});
test("speak posts the text and language and returns the audio pieces", async () => {
  let seen: { url: string; body: unknown } | null = null;
  globalThis.fetch = (async (url: URL, init: RequestInit) => {
    seen = { url: String(url), body: JSON.parse(String(init.body)) };
    return new Response(JSON.stringify({ audio: ["QUJD", "REVG"] }), { status: 200 });
  }) as typeof fetch;
  const audio = await speak("http://127.0.0.1:4000/a/desk/key/", "Namaste", "hi-IN");
  expect(audio).toEqual(["QUJD", "REVG"]);
  expect(seen).toEqual({ url: "http://127.0.0.1:4000/a/desk/key/tts", body: { text: "Namaste", language: "hi-IN" } });
});
test("speak turns the server's reason into the error", async () => {
  globalThis.fetch = (async () => new Response(JSON.stringify({ error: "this team doesn't speak its replies" }), { status: 403 })) as typeof fetch;
  await expect(speak("http://x.test/a/t/k/", "hi", "en-IN")).rejects.toThrow("doesn't speak");
  globalThis.fetch = (async () => new Response("<html>", { status: 502 })) as typeof fetch;
  await expect(speak("http://x.test/a/t/k/", "hi", "en-IN")).rejects.toThrow("502");
});
test("speak refuses an answer without audio", async () => {
  globalThis.fetch = (async () => new Response(JSON.stringify({ audio: "nope" }), { status: 200 })) as typeof fetch;
  await expect(speak("http://x.test/a/t/k/", "hi", "en-IN")).rejects.toThrow("no audio");
});

test("joinText keeps what was typed and adds what was said", () => {
  expect(joinText("typed", "said")).toBe("typed said");
  expect(joinText("  typed  ", " said ")).toBe("typed said");
  expect(joinText("", "said")).toBe("said");
  expect(joinText(undefined, "said")).toBe("said");
});
test("transcribe sends the recording as it is and returns the text and language", async () => {
  let seen: { url: string; type: string | null; size: number } | null = null;
  globalThis.fetch = (async (url: URL, init: RequestInit) => {
    seen = { url: String(url), type: new Headers(init.headers).get("content-type"), size: (init.body as Blob).size };
    return new Response(JSON.stringify({ text: " namaste ", language: "hi-IN" }), { status: 200 });
  }) as typeof fetch;
  const out = await transcribe("http://x.test/a/t/k/", new Blob(["12345"], { type: "audio/ogg" }));
  expect(out).toEqual({ text: "namaste", language: "hi-IN" });
  expect(seen).toEqual({ url: "http://x.test/a/t/k/stt", type: "audio/ogg", size: 5 });
});
test("transcribe turns the server's reason into the error, and refuses an empty answer", async () => {
  globalThis.fetch = (async () => new Response(JSON.stringify({ error: "this team doesn't listen" }), { status: 403 })) as typeof fetch;
  await expect(transcribe("http://x.test/a/t/k/", new Blob(["x"]))).rejects.toThrow("doesn't listen");
  globalThis.fetch = (async () => new Response(JSON.stringify({ text: "  " }), { status: 200 })) as typeof fetch;
  await expect(transcribe("http://x.test/a/t/k/", new Blob(["x"]))).rejects.toThrow("Nothing was heard");
  globalThis.fetch = (async () => new Response("<html>", { status: 502 })) as typeof fetch;
  await expect(transcribe("http://x.test/a/t/k/", new Blob(["x"]))).rejects.toThrow("502");
});
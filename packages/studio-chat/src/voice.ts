export interface Language {
  code: string;
  name: string;
}
export interface ChatInfo {
  languages: Language[];
  voice: { input: boolean; output: boolean };
}

const KEY = "studio-chat-language";

export function savedLanguage(): string | null {
  try {
    return localStorage.getItem(KEY);
  } catch {
    return null;
  }
}
export function saveLanguage(code: string): void {
  try {
    localStorage.setItem(KEY, code);
  } catch {
    // Not saved; the choice still applies until the page closes.
  }
}
/** The language to use: the saved one if the team offers it, else the team's first, else none. */
export function pickLanguage(languages: Language[], saved: string | null): string | null {
  return languages.find((l) => l.code === saved)?.code ?? languages[0]?.code ?? null;
}

/** Ask the server to speak `text`. Returns base64 WAV audio, one entry per piece, in order. */
export async function speak(base: string, text: string, language: string, signal?: AbortSignal): Promise<string[]> {
  const r = await fetch(new URL("tts", base), {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ text, language }),
    signal,
  });
  const v = (await r.json().catch(() => null)) as { audio?: unknown; error?: unknown } | null;
  if (!r.ok) throw new Error(typeof v?.error === "string" ? v.error : `The server answered ${r.status}.`);
  if (!Array.isArray(v?.audio) || !v.audio.every((a) => typeof a === "string")) throw new Error("The server sent no audio.");
  return v.audio as string[];
}

function toUrl(b64: string): string {
  const bin = atob(b64);
  const bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
  return URL.createObjectURL(new Blob([bytes], { type: "audio/wav" }));
}

/** Plays the pieces of one reply in order. Starting another reply, or `stop`, ends the current one. */
export function createPlayer(onPlaying: (playing: boolean) => void) {
  let current: HTMLAudioElement | null = null;
  let run = 0;
  const stop = () => {
    run++;
    current?.pause();
    current = null;
    onPlaying(false);
  };
  const play = async (pieces: string[]): Promise<void> => {
    stop();
    const me = run;
    const urls = pieces.map(toUrl);
    onPlaying(true);
    try {
      for (const url of urls) {
        if (run !== me) return;
        await new Promise<void>((resolve, reject) => {
          const a = new Audio(url);
          current = a;
          a.onended = () => resolve();
          a.onerror = () => reject(new Error("This browser can't play the audio."));
          a.play().catch(reject);
        });
      }
    } finally {
      urls.forEach((u) => URL.revokeObjectURL(u));
      if (run === me) {
        current = null;
        onPlaying(false);
      }
    }
  };
  return { play, stop };
}

/** The longest recording Sarvam accepts, in seconds. The page stops at this point. */
export const MAX_RECORDING_SECONDS = 30;

/**
 * Ask for the microphone before recording starts, so a refusal is explained on the page
 * (the recorder itself only logs it). Returns the reason it can't record, or null if it can.
 */
export async function microphoneProblem(): Promise<string | null> {
  const devices = typeof navigator === "undefined" ? undefined : navigator.mediaDevices;
  if (!devices?.getUserMedia || typeof MediaRecorder === "undefined") {
    return "Voice input needs a browser that can record, and a page opened over https or on this PC.";
  }
  try {
    const stream = await devices.getUserMedia({ audio: true });
    stream.getTracks().forEach((t) => t.stop());
    return null;
  } catch (e) {
    const name = e instanceof Error ? e.name : "";
    if (name === "NotAllowedError") return "Microphone access is blocked. Allow it for this page in the browser, then try again.";
    if (name === "NotFoundError") return "No microphone was found.";
    return "Couldn't start the microphone.";
  }
}

/** Send a recording to the server. Returns what was said and, if it is one the team offers, the language heard. */
export async function transcribe(base: string, audio: Blob, signal?: AbortSignal): Promise<{ text: string; language: string | null }> {
  const r = await fetch(new URL("stt", base), {
    method: "POST",
    headers: { "content-type": audio.type || "audio/webm" },
    body: audio,
    signal,
  });
  const v = (await r.json().catch(() => null)) as { text?: unknown; language?: unknown; error?: unknown } | null;
  if (!r.ok) throw new Error(typeof v?.error === "string" ? v.error : `The server answered ${r.status}.`);
  if (typeof v?.text !== "string" || !v.text.trim()) throw new Error("Nothing was heard.");
  return { text: v.text.trim(), language: typeof v.language === "string" ? v.language : null };
}

/** Add what was said to what is already typed. */
export function joinText(typed: string | undefined, said: string): string {
  return [typed?.trim(), said.trim()].filter(Boolean).join(" ");
}
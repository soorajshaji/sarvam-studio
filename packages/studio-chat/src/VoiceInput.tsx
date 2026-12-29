import { CopilotChatInput, type CopilotChatInputProps } from "@copilotkit/react-core/v2";
import { createContext, useCallback, useContext, useEffect, useRef, useState } from "react";
import { joinText, MAX_RECORDING_SECONDS, microphoneProblem, transcribe } from "./voice";

/** Button names. Set on the chat as `labels`, and used here to find the button that ends a recording. */
export const VOICE_LABELS = {
  chatInputToolbarStartTranscribeButtonLabel: "Speak a message",
  chatInputToolbarCancelTranscribeButtonLabel: "Cancel recording",
  chatInputToolbarFinishTranscribeButtonLabel: "Use recording",
};

export interface VoiceInputContext {
  /** The page's address, which the server routes hang off. */
  base: string;
  /** Show a message above the chat, or clear it with null. */
  notify: (message: string | null) => void;
  /** The language the server heard, when it is one the team offers. */
  heard: (language: string) => void;
}
export const VoiceContext = createContext<VoiceInputContext | null>(null);

type Mode = "input" | "transcribe" | "processing";

/**
 * The chat's message box with a microphone. A recording is sent to the server and what
 * was said is added to the box, so the person can fix it before sending.
 */
export function VoiceInput(props: CopilotChatInputProps) {
  const ctx = useContext(VoiceContext);
  const [mode, setMode] = useState<Mode>("input");
  const box = useRef<HTMLDivElement>(null);
  // The composer calls these with whatever was typed at the time; keep the newest.
  const typed = useRef(props.value);
  typed.current = props.value;
  const onChange = useRef(props.onChange);
  onChange.current = props.onChange;

  const start = useCallback(async () => {
    ctx?.notify(null);
    const problem = await microphoneProblem();
    if (problem) {
      ctx?.notify(problem);
      return;
    }
    setMode("transcribe");
  }, [ctx]);

  const finishWithAudio = useCallback(
    async (audio: Blob) => {
      if (!ctx) return;
      setMode("processing");
      try {
        const said = await transcribe(ctx.base, audio);
        onChange.current?.(joinText(typed.current, said.text));
        if (said.language) ctx.heard(said.language);
      } catch (e) {
        ctx.notify(e instanceof Error ? e.message : "Couldn't turn the recording into text.");
      }
    },
    [ctx],
  );

  // Sarvam takes 30 seconds at most, so end the recording there by pressing the same button a person would.
  useEffect(() => {
    if (mode !== "transcribe") return;
    const timer = setTimeout(() => {
      const done = box.current?.querySelector<HTMLButtonElement>(`button[aria-label="${VOICE_LABELS.chatInputToolbarFinishTranscribeButtonLabel}"]`);
      done?.click();
    }, MAX_RECORDING_SECONDS * 1000);
    return () => clearTimeout(timer);
  }, [mode]);

  return (
    <div ref={box} style={{ display: "contents" }}>
      <CopilotChatInput
        {...props}
        mode={mode}
        onStartTranscribe={start}
        onCancelTranscribe={() => setMode("input")}
        onFinishTranscribe={() => setMode("input")}
        onFinishTranscribeWithAudio={finishWithAudio}
      />
    </div>
  );
}

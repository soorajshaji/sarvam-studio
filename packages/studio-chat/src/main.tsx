import { basicCatalog } from "@copilotkit/a2ui-renderer";
import { CopilotChat, CopilotKit, HttpAgent } from "@copilotkit/react-core/v2";
import "@copilotkit/react-core/v2/styles.css";
import { StrictMode, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import "./chat.css";
import { Banner, Footer, Header, type TeamInfo } from "./Header";
import { isDark, nextTheme, saveTheme, savedTheme, type ThemeChoice } from "./theme";
import { VOICE_LABELS, VoiceContext, VoiceInput, type VoiceInputContext } from "./VoiceInput";
import { createPlayer, pickLanguage, saveLanguage, savedLanguage, speak } from "./voice";

/** A2UI v0.9 basic catalog; the server names it on every surface. */
const a2ui = { catalog: basicCatalog };
/** Same name the server reads (see `agui::LANGUAGE_HEADER`). */
const LANGUAGE_HEADER = "x-chat-language";

/** The page lives at /a/<team>/<key>/; the team's AG-UI endpoint is next to it. */
export function App({ base = location.href }: { base?: string }) {
  const [team, setTeam] = useState<TeamInfo | null>(null);
  const [loadFailed, setLoadFailed] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  // Bumped by "New chat": a fresh agent and provider start an empty conversation.
  const [session, setSession] = useState(0);
  const [theme, setTheme] = useState<ThemeChoice>(savedTheme);
  const [chosen, setChosen] = useState<string | null>(savedLanguage);
  const [speaking, setSpeaking] = useState(false);

  const languages = team?.chat?.languages ?? [];
  const language = pickLanguage(languages, chosen);
  // The agent reads the language when each request goes out, so a change applies to the next message.
  const languageRef = useRef<string | null>(null);
  languageRef.current = language;

  // Local only: the server takes requests from this PC and checks the key in the path.
  const agents = useMemo(
    () => ({
      team: new HttpAgent({
        url: new URL("agui", base).toString(),
        fetch: (url, init) => {
          const headers = new Headers(init.headers);
          const lang = languageRef.current;
          if (lang) headers.set(LANGUAGE_HEADER, lang);
          return fetch(url, { ...init, headers });
        },
      }),
    }),
    // `session` is a deliberate dependency: it forces a new agent.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [base, session],
  );

  const player = useMemo(() => createPlayer(setSpeaking), []);
  useEffect(() => () => player.stop(), [player]);

  useEffect(() => {
    fetch(new URL("info", base))
      .then((r) => (r.ok ? r.json() : Promise.reject(new Error(String(r.status)))))
      .then((t: TeamInfo) => {
        setTeam(t);
        setLoadFailed(false);
        if (t?.name) document.title = t.name;
      })
      .catch(() => {
        setTeam(null);
        setLoadFailed(true);
      });
  }, [base]);

  // Follow the system theme while the choice is "system".
  useEffect(() => {
    const apply = () => document.documentElement.classList.toggle("dark", isDark(theme));
    apply();
    if (theme !== "system" || typeof matchMedia !== "function") return;
    const mq = matchMedia("(prefers-color-scheme: dark)");
    mq.addEventListener?.("change", apply);
    return () => mq.removeEventListener?.("change", apply);
  }, [theme]);

  const cycleTheme = () => {
    const next = nextTheme(theme);
    saveTheme(next);
    setTheme(next);
  };
  const chooseLanguage = (code: string) => {
    saveLanguage(code);
    setChosen(code);
  };
  const newChat = () => {
    player.stop();
    setNotice(null);
    setSession((s) => s + 1);
  };

  const canSpeak = team?.chat?.voice.output === true;
  const canListen = team?.chat?.voice.input === true;
  const readAloud = useCallback(
    (message: { content?: unknown }) => {
      const text = typeof message.content === "string" ? message.content : "";
      setNotice(null);
      speak(base, text, languageRef.current ?? "en-IN")
        .then((audio) => player.play(audio))
        .catch((e: unknown) => {
          player.stop();
          setNotice(`Couldn't speak this reply. ${e instanceof Error ? e.message : ""}`.trim());
        });
    },
    [base, player],
  );
  // A language heard in a recording switches the picker, if the team offers it.
  const heard = useCallback(
    (code: string) => {
      if (languages.some((l) => l.code === code)) chooseLanguage(code);
    },
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [languages],
  );
  const voiceInput = useMemo<VoiceInputContext>(() => ({ base, notify: setNotice, heard }), [base, heard]);
  // Without voice settings the page keeps CopilotKit's own defaults.
  const messageView = useMemo(() => (canSpeak ? { assistantMessage: { onReadAloud: readAloud } } : undefined), [canSpeak, readAloud]);

  return (
    <div className="page">
      <Header
        team={team}
        theme={theme}
        onTheme={cycleTheme}
        onNewChat={newChat}
        languages={languages}
        language={language}
        onLanguage={chooseLanguage}
        speaking={speaking}
        onStop={player.stop}
      />
      {loadFailed && <Banner>Can't load this team. The link may be wrong, or the server may have stopped.</Banner>}
      {!loadFailed && notice && <Banner>{notice}</Banner>}
      <main className="chat">
        <CopilotKit key={session} agents__unsafe_dev_only={agents} a2ui={a2ui} enableInspector={false}>
          <VoiceContext.Provider value={voiceInput}>
            <CopilotChat agentId="team" messageView={messageView} input={canListen ? VoiceInput : undefined} labels={canListen ? VOICE_LABELS : undefined} />
          </VoiceContext.Provider>
        </CopilotKit>
      </main>
      <Footer />
    </div>
  );
}

const root = document.getElementById("root");
if (root) {
  createRoot(root).render(
    <StrictMode>
      <App />
    </StrictMode>,
  );
}

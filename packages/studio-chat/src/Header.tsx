import type { ThemeChoice } from "./theme";
import type { ChatInfo, Language } from "./voice";

export interface TeamInfo {
  name: string;
  description?: string | null;
  /** Null when the team has no chat settings. */
  chat?: ChatInfo | null;
}

const THEME_LABEL: Record<ThemeChoice, string> = { system: "Theme: system", light: "Theme: light", dark: "Theme: dark" };
const THEME_ICON: Record<ThemeChoice, string> = { system: "◐", light: "☀", dark: "☾" };

/** First letter of the team name, for the avatar. */
export function initial(name: string | undefined): string {
  const c = [...(name ?? "").trim()][0];
  return c ? c.toUpperCase() : "S";
}

export function Header({
  team,
  theme,
  onTheme,
  onNewChat,
  languages = [],
  language = null,
  onLanguage = () => {},
  speaking = false,
  onStop = () => {},
}: {
  team: TeamInfo | null;
  theme: ThemeChoice;
  onTheme: () => void;
  onNewChat: () => void;
  languages?: Language[];
  language?: string | null;
  onLanguage?: (code: string) => void;
  speaking?: boolean;
  onStop?: () => void;
}) {
  return (
    <header className="bar">
      <div className="avatar" aria-hidden="true">
        {initial(team?.name)}
      </div>
      <div className="title">
        <h1>{team?.name ?? "Chat"}</h1>
        {team?.description && <p>{team.description}</p>}
      </div>
      <div className="actions">
        {speaking && (
          <button type="button" className="icon-btn" onClick={onStop} aria-label="Stop speaking" title="Stop speaking">
            ■
          </button>
        )}
        {languages.length > 0 && (
          <select className="lang" value={language ?? ""} onChange={(e) => onLanguage(e.target.value)} aria-label="Language" title="Language">
            {languages.map((l) => (
              <option key={l.code} value={l.code}>
                {l.name}
              </option>
            ))}
          </select>
        )}
        <button type="button" className="icon-btn" onClick={onNewChat} aria-label="New chat" title="New chat">
          +
        </button>
        <button type="button" className="icon-btn" onClick={onTheme} aria-label={THEME_LABEL[theme]} title={THEME_LABEL[theme]}>
          {THEME_ICON[theme]}
        </button>
      </div>
    </header>
  );
}

export function Banner({ children }: { children: string }) {
  return (
    <div className="banner" role="alert">
      {children}
    </div>
  );
}

export function Footer() {
  return <footer className="foot">Made with Sarvam Studio, an unofficial tool.</footer>;
}

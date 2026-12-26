import { Check, KeyRound, X } from "lucide-react";
import { useEffect, useState } from "react";
import type { StudioApi } from "./api";
import type { Theme } from "./theme";

const field = "h-9 w-full rounded-lg border border-line bg-bg px-2.5 text-[13px] text-fg outline-none placeholder:text-faint focus:border-accent";
const label = "mb-1.5 block text-[12px] font-medium text-faint";
const THEMES: { value: Theme; name: string }[] = [
  { value: "system", name: "System" },
  { value: "light", name: "Light" },
  { value: "dark", name: "Dark" },
];

/** App settings for the standalone Studio app: theme and the Sarvam API key. */
export function SettingsPanel({ api, theme, onTheme, onKeySaved, onClose }: { api: StudioApi; theme: Theme; onTheme: (t: Theme) => void; onKeySaved: () => void; onClose: () => void }) {
  const [hasKey, setHasKey] = useState<boolean | null>(null);
  const [key, setKey] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [saved, setSaved] = useState(false);

  useEffect(() => {
    api.hasApiKey().then(setHasKey, () => setHasKey(false));
  }, [api]);

  return (
    <div className="grid gap-6 p-4">
      <div className="flex items-center justify-between">
        <span className="text-[15px] font-medium text-fg">Settings</span>
        <button type="button" className="studio-icon-btn" aria-label="Close" onClick={onClose}>
          <X size={16} />
        </button>
      </div>

      <section aria-label="Appearance">
        <span className={label}>Theme</span>
        <div role="radiogroup" aria-label="Theme" className="grid grid-cols-3 gap-1 rounded-lg bg-raised p-1">
          {THEMES.map((t) => (
            <button key={t.value} type="button" role="radio" aria-checked={theme === t.value} className="studio-seg" onClick={() => onTheme(t.value)}>
              {t.name}
            </button>
          ))}
        </div>
        <p className="mt-1.5 text-[12px] leading-snug text-faint">System follows your computer's light or dark mode.</p>
      </section>

      <section aria-labelledby="studio-settings-key">
        <span id="studio-settings-key" className={label}>
          API key
        </span>
        <p className="mb-2 flex items-center gap-1.5 text-[13px] text-fg">
          {hasKey === null ? (
            <span className="text-faint">Checking…</span>
          ) : hasKey ? (
            <>
              <Check size={14} className="text-success" aria-hidden /> Saved in this computer's keychain.
            </>
          ) : (
            <>
              <KeyRound size={14} className="text-warning" aria-hidden /> Not set. Teams can't run until you add one.
            </>
          )}
        </p>
        <form
          className="grid gap-2"
          onSubmit={async (e) => {
            e.preventDefault();
            if (!key.trim() || busy) return;
            setBusy(true);
            setError(null);
            setSaved(false);
            try {
              await api.setApiKey(key.trim());
              setKey("");
              setHasKey(true);
              setSaved(true);
              onKeySaved();
            } catch (err) {
              setError(String(err));
            } finally {
              setBusy(false);
            }
          }}
        >
          <input
            className={field}
            type="password"
            autoComplete="off"
            aria-label="Sarvam API key"
            placeholder={hasKey ? "Paste a new key to replace it" : "Paste your key"}
            value={key}
            onChange={(e) => (setKey(e.target.value), setSaved(false))}
          />
          {error && <p className="text-[12px] text-danger">{error}</p>}
          {saved && <p className="text-[12px] text-success">Key checked with Sarvam and saved.</p>}
          <div className="flex items-center justify-between gap-2">
            <span className="text-[12px] leading-snug text-faint">Checked with Sarvam before it is saved. Get a key at dashboard.sarvam.ai.</span>
            <button type="submit" className="studio-btn studio-btn-primary shrink-0" disabled={!key.trim() || busy}>
              {busy ? "Checking…" : "Save key"}
            </button>
          </div>
        </form>
      </section>
    </div>
  );
}

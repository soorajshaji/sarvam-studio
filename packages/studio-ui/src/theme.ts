import { useEffect, useState } from "react";

export type Theme = "system" | "light" | "dark";

const KEY = "sarvam-studio.theme";

export function storedTheme(): Theme {
  try {
    const t = localStorage.getItem(KEY);
    return t === "light" || t === "dark" ? t : "system";
  } catch {
    return "system";
  }
}

/** Set `data-theme` on <html>, which switches every token in tokens.css. */
export function applyTheme(t: Theme) {
  const dark = t === "dark" || (t === "system" && !prefersLight()?.matches);
  document.documentElement.dataset.theme = dark ? "dark" : "light";
}

/** `undefined` where the page can't tell (no matchMedia). */
function prefersLight(): MediaQueryList | undefined {
  return typeof matchMedia === "function" ? matchMedia("(prefers-color-scheme: light)") : undefined;
}

/**
 * The saved theme, applied to the page and kept in step with the OS while it is "system".
 * With `enabled` false the page is left alone (the host app owns the theme).
 */
export function useTheme(enabled = true): [Theme, (t: Theme) => void] {
  const [theme, setTheme] = useState<Theme>(storedTheme);
  useEffect(() => {
    if (!enabled) return;
    applyTheme(theme);
    const mq = prefersLight();
    if (theme !== "system" || !mq) return;
    const follow = () => applyTheme("system");
    mq.addEventListener("change", follow);
    return () => mq.removeEventListener("change", follow);
  }, [theme, enabled]);
  const set = (t: Theme) => {
    try {
      localStorage.setItem(KEY, t);
    } catch {
      // Private mode: the choice lasts for this session only.
    }
    setTheme(t);
  };
  return [theme, set];
}

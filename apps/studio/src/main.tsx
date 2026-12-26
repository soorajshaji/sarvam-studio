import { applyTheme, storedTheme, Studio, tauriApi, type StudioApi } from "sarvam-studio";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "./index.css";

async function start() {
  let api: StudioApi = tauriApi(invoke, listen);
  // `pnpm dev` in a plain browser: preview with sample data.
  if (import.meta.env.DEV && !("__TAURI_INTERNALS__" in window)) api = (await import("./demo")).demoApi();
  // Before the first paint, so the saved theme never flashes the other one.
  applyTheme(storedTheme());
  createRoot(document.getElementById("root")!).render(
    <StrictMode>
      <div className="h-full">
        <Studio api={api} settings />
      </div>
    </StrictMode>,
  );
}
void start();

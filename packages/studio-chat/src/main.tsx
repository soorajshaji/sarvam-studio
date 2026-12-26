import { basicCatalog } from "@copilotkit/a2ui-renderer";
import { CopilotChat, CopilotKit, HttpAgent } from "@copilotkit/react-core/v2";
import "@copilotkit/react-core/v2/styles.css";
import { StrictMode, useEffect, useMemo, useState } from "react";
import { createRoot } from "react-dom/client";
import "./chat.css";

/** A2UI v0.9 basic catalog; the server names it on every surface. */
const a2ui = { catalog: basicCatalog };

/** The page lives at /a/<team>/<key>/; the team's AG-UI endpoint is next to it. */
export function App({ base = location.href }: { base?: string }) {
  const [team, setTeam] = useState<{ name: string; description?: string | null } | null>(null);
  // Local only: the server takes requests from this PC and checks the key in the path.
  const agents = useMemo(() => ({ team: new HttpAgent({ url: new URL("agui", base).toString() }) }), [base]);

  useEffect(() => {
    fetch(new URL("info", base))
      .then((r) => (r.ok ? r.json() : null))
      .then((t) => {
        setTeam(t);
        if (t?.name) document.title = t.name;
      })
      .catch(() => setTeam(null));
  }, [base]);

  return (
    <CopilotKit agents__unsafe_dev_only={agents} a2ui={a2ui}>
      <div className="page">
        <header className="bar">
          <h1>{team?.name ?? "Chat"}</h1>
          {team?.description && <p>{team.description}</p>}
        </header>
        <main className="chat">
          <CopilotChat agentId="team" />
        </main>
      </div>
    </CopilotKit>
  );
}

const root = document.getElementById("root");
if (root) {
  if (matchMedia("(prefers-color-scheme: dark)").matches) document.documentElement.classList.add("dark");
  createRoot(root).render(
    <StrictMode>
      <App />
    </StrictMode>,
  );
}

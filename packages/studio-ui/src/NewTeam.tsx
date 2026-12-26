import { useEffect, useRef, useState } from "react";

const field = "h-9 w-full rounded-lg border border-line bg-bg px-2.5 text-[13px] text-fg outline-none placeholder:text-faint focus:border-accent";

/**
 * Name a new team. Opens next to the button that asked for it; Escape or a
 * click outside closes it.
 */
export function NewTeamForm({ onCreate, onClose, className = "" }: { onCreate: (name: string) => Promise<void>; onClose: () => void; className?: string }) {
  const [name, setName] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const box = useRef<HTMLFormElement>(null);

  useEffect(() => {
    const key = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    // The button that opens the form toggles it itself.
    const click = (e: PointerEvent) => {
      const t = e.target as Element;
      if (box.current && !box.current.contains(t) && !t.closest?.("[data-new-team]")) onClose();
    };
    window.addEventListener("keydown", key);
    window.addEventListener("pointerdown", click);
    return () => {
      window.removeEventListener("keydown", key);
      window.removeEventListener("pointerdown", click);
    };
  }, [onClose]);

  return (
    <form
      ref={box}
      role="dialog"
      aria-label="New team"
      className={`studio-float studio-pop z-30 grid w-[300px] gap-3 p-4 text-left ${className}`}
      onSubmit={async (e) => {
        e.preventDefault();
        if (!name.trim() || busy) return;
        setBusy(true);
        setError(null);
        try {
          await onCreate(name.trim());
        } catch (err) {
          setError(String(err));
          setBusy(false);
        }
      }}
    >
      <div>
        <div className="text-[14px] font-medium text-fg">New team</div>
        <p className="mt-0.5 text-[12px] leading-snug text-faint">It starts with one orchestrator. Add agents on the canvas.</p>
      </div>
      <input className={field} autoFocus aria-label="Team name" placeholder="e.g. Booking" maxLength={80} value={name} onChange={(e) => setName(e.target.value)} />
      {error && <p className="text-[12px] text-danger">{error}</p>}
      <div className="flex justify-end gap-1.5">
        <button type="button" className="studio-btn" onClick={onClose}>
          Cancel
        </button>
        <button type="submit" className="studio-btn studio-btn-primary" disabled={!name.trim() || busy}>
          {busy ? "Creating…" : "Create team"}
        </button>
      </div>
    </form>
  );
}

import { Check, Copy, ExternalLink, X } from "lucide-react";
import QRCode from "qrcode";
import { useEffect, useState } from "react";

interface Props {
  url: string;
  onClose: () => void;
  onUndeploy: () => void;
  onOpen: () => void;
}

/** The deployed link, under the Deploy button. */
export function DeployCard({ url, onClose, onUndeploy, onOpen }: Props) {
  const [qr, setQr] = useState("");
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    QRCode.toDataURL(url, { margin: 1, width: 192 }).then(setQr, () => setQr(""));
  }, [url]);
  useEffect(() => {
    const k = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", k);
    return () => window.removeEventListener("keydown", k);
  }, [onClose]);
  return (
    <div className="studio-float studio-pop absolute top-14 right-3 z-20 w-[340px] p-4" role="dialog" aria-label="Team is live">
      <div className="flex items-start gap-2">
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-2 text-[14px] font-medium text-fg">
            <span className="studio-live-dot" aria-hidden /> Live on this PC
          </div>
          <p className="mt-1 text-[12px] leading-snug text-faint">Open it in a browser on this computer. It keeps working when the app is closed.</p>
        </div>
        <button type="button" className="studio-icon-btn" aria-label="Close" onClick={onClose}>
          <X size={16} />
        </button>
      </div>
      <div className="mt-3 flex items-center gap-3">
        {qr && <img src={qr} alt="QR code of the link" width={84} height={84} className="rounded-md bg-white p-1" />}
        <code className="block min-w-0 flex-1 rounded-lg bg-raised px-2.5 py-2 font-mono text-[11px] leading-relaxed break-all text-muted">{url}</code>
      </div>
      <div className="mt-3 flex gap-2">
        <button type="button" className="studio-btn flex-1 justify-center" onClick={() => navigator.clipboard?.writeText(url).then(() => setCopied(true))}>
          {copied ? <Check size={14} /> : <Copy size={14} />} {copied ? "Copied" : "Copy link"}
        </button>
        <button type="button" className="studio-btn studio-btn-primary flex-1 justify-center" onClick={onOpen}>
          <ExternalLink size={14} /> Open chat
        </button>
      </div>
      <button type="button" className="mt-3 text-[12px] text-faint underline-offset-2 hover:text-danger hover:underline" onClick={onUndeploy}>
        Take it down
      </button>
    </div>
  );
}

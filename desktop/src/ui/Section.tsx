import { Copy } from "lucide-react";
import { useId, type ReactNode } from "react";
import { Button, ICON_STROKE } from "./primitives";
import { useToast } from "./Toasts";

export function Section({ title, children, aside }: { title: string; children: ReactNode; aside?: ReactNode }) {
  const id = useId();
  return (
    <section className="section" aria-labelledby={id}>
      <div className="section__head">
        <h2 className="section__title" id={id}>
          {title}
        </h2>
        {aside}
      </div>
      {children}
    </section>
  );
}

export function Fact({ label, children, detail }: { label: string; children: ReactNode; detail?: ReactNode }) {
  return (
    <div className="fact">
      <dt className="fact__label">{label}</dt>
      <dd className="fact__value">
        {children}
        {detail ? <span className="fact__detail">{detail}</span> : null}
      </dd>
    </div>
  );
}

export function CopyButton({ text, label }: { text: string; label: string }) {
  const toast = useToast();
  return (
    <Button
      variant="ghost"
      size="sm"
      iconOnly
      icon={<Copy strokeWidth={ICON_STROKE} aria-hidden="true" />}
      onClick={async () => {
        try {
          await navigator.clipboard.writeText(text);
          toast({ title: "Copied", text: label });
        } catch {
          toast({ title: "Could not copy", text: "The clipboard is not available.", tone: "error" });
        }
      }}
    >
      {`Copy ${label.toLowerCase()}`}
    </Button>
  );
}

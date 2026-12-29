import "./contrast.css";
import { useEffect, useRef, useState, type FocusEvent, type ReactNode } from "react";
import { ProgressBar as RacProgressBar } from "react-aria-components";
import { AlertTriangle, CircleAlert, Info, X } from "lucide-react";
import { cx } from "./cx";
import { IconButton } from "./Button";

export type BannerKind = "info" | "warning" | "error";

const ICONS = { info: Info, warning: AlertTriangle, error: CircleAlert } as const;

/**
 * Selbsttätiges Schließen einer Meldung nach `ms` (06 OUT-006, Nachtrag 09.12.2026): Die Frist beginnt mit dem
 * Erscheinen, ruht, solange der Mauszeiger über der Meldung liegt oder der Fokus in ihr steht, und beginnt danach neu.
 * Ohne `ms` bleibt die Meldung stehen, bis der Nutzer sie schließt.
 */
function useAutoDismiss(ms: number | undefined, onDismiss: (() => void) | undefined) {
  const [hover, setHover] = useState(false);
  const [focus, setFocus] = useState(false);
  const dismiss = useRef(onDismiss);
  dismiss.current = onDismiss;
  const paused = hover || focus;
  useEffect(() => {
    if (!ms || paused) return;
    const timer = setTimeout(() => dismiss.current?.(), ms);
    return () => clearTimeout(timer);
  }, [ms, paused]);
  if (!ms) return {};
  return {
    onMouseEnter: () => setHover(true),
    onMouseLeave: () => setHover(false),
    onFocus: () => setFocus(true),
    onBlur: (e: FocusEvent<HTMLDivElement>) => {
      if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setFocus(false);
    },
  };
}

/**
 * Nicht modale Meldung (Banner/Toast) mit optionaler Aktion; Form + Text, nie nur Farbe. Text, Aktion und „Schließen“
 * bleiben innerhalb der Meldung; lange Wörter (Pfade) brechen an beliebiger Stelle um (06 OUT-006, Nachtrag 09.12.2026).
 * `autoDismissMs` schließt die Meldung über `onDismiss` nach der Frist (siehe `useAutoDismiss`).
 */
export function Banner({ kind = "info", children, action, onDismiss, dismissLabel, autoDismissMs }: {
  kind?: BannerKind;
  children: ReactNode;
  action?: ReactNode;
  onDismiss?: () => void;
  dismissLabel?: string;
  autoDismissMs?: number;
}) {
  const Icon = ICONS[kind];
  const auto = useAutoDismiss(onDismiss ? autoDismissMs : undefined, onDismiss);
  return (
    <div className={cx("os-banner", `os-banner-${kind}`)} role={kind === "error" ? "alert" : "status"} {...auto}>
      <Icon size={14} aria-hidden />
      <div className="os-banner-text">{children}</div>
      {action}
      {onDismiss && <IconButton label={dismissLabel ?? "×"} icon={<X size={12} />} onPress={onDismiss} />}
    </div>
  );
}

/** Bereich für Toasts; `aria-live="polite"` nur für seltene Zustandswechsel (2.10). */
export function ToastRegion({ children, label }: { children?: ReactNode; label: string }) {
  return (
    <div className="os-toast-region" role="region" aria-label={label} aria-live="polite">
      {children}
    </div>
  );
}

/** Fortschrittsbalken (determiniert, wenn `value` gesetzt ist). */
export function ProgressBar({ label, value, max = 100 }: { label: string; value?: number | null; max?: number }) {
  const determinate = value !== undefined && value !== null;
  return (
    <RacProgressBar className="os-progress" aria-label={label} value={determinate ? value : undefined} maxValue={max} isIndeterminate={!determinate}>
      {({ percentage }) => <div className="os-progress-track"><div className="os-progress-fill" style={determinate ? { transform: `scaleX(${(percentage ?? 0) / 100})` } : undefined} /></div>}
    </RacProgressBar>
  );
}

/** Kleines Etikett (Segment, Issue-Typ, Priorität). */
export function Badge({ children, tone = "neutral", color }: { children: ReactNode; tone?: "neutral" | "accent" | "warning" | "danger"; color?: string }) {
  return (
    <span className={cx("os-badge", `os-badge-${tone}`)} style={color ? { background: color } : undefined}>
      {children}
    </span>
  );
}

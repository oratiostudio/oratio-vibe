import { useEffect, useLayoutEffect, useRef, type KeyboardEvent, type MouseEvent, type ReactNode } from "react";
import { XIcon } from "@primer/octicons-react";
import { arrowStep, focusLost, trapIndex } from "../lib/board";

const FOCUSABLE = 'button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), summary, [tabindex]:not([tabindex="-1"])';

/**
 * A modal dialog over the page. Focus moves in and stays in; Esc, the close button and a click on the backdrop close it;
 * the page behind does not scroll; focus goes back to `returnTo()` or to what had it before.
 */
export function Modal({ label, onClose, returnTo, contentKey, lead, nav, onStep, footer, children }: {
  label: string; onClose: () => void; returnTo?: () => HTMLElement | null; /** Changes when the content is replaced. */ contentKey: string;
  /** The start of the header, and its controls before Close. */ lead?: ReactNode; nav?: ReactNode;
  /** Left and Right arrow keys. */ onStep?: (by: -1 | 1) => void;
  /** An action bar under the body. Header and bar stay put; only the body scrolls. */ footer?: ReactNode; children: ReactNode;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  const body = useRef<HTMLDivElement>(null);
  const downOnBackdrop = useRef(false);
  const back = useRef(returnTo);
  back.current = returnTo;

  useLayoutEffect(() => {
    const d = ref.current!;
    const opener = document.activeElement as HTMLElement | null;
    const root = document.documentElement;
    const overflow = root.style.overflow;
    root.style.overflow = "hidden";
    d.showModal();
    return () => {
      root.style.overflow = overflow;
      d.close();
      const target = back.current?.() ?? opener;
      if (target?.isConnected) target.focus();
    };
  }, []);

  // New content: start at its top, and keep focus inside when the control that was used is gone or disabled.
  useEffect(() => {
    if (body.current) body.current.scrollTop = 0;
    const d = ref.current;
    if (d && focusLost(d, document.activeElement)) d.focus();
  }, [contentKey]);
  // An update can take away the control that has the keyboard, with the same content open.
  useEffect(() => {
    const d = ref.current;
    if (d && focusLost(d, document.activeElement)) d.focus();
  });

  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); onClose(); return; }
    const by = onStep && arrowStep(e, (e.target as HTMLElement).matches("input, textarea, select, [contenteditable]"));
    if (by) { e.preventDefault(); onStep(by); return; }
    if (e.key !== "Tab") return;
    const all = [...ref.current!.querySelectorAll<HTMLElement>(FOCUSABLE)];
    const to = trapIndex(all.length, all.indexOf(document.activeElement as HTMLElement), e.shiftKey);
    if (to !== null) { e.preventDefault(); all[to].focus(); }
  };
  // The dialog has no padding, so a click that lands on it (not on its content) is on the backdrop.
  const onClick = (e: MouseEvent) => { if (downOnBackdrop.current && e.target === ref.current) onClose(); };

  return (
    <dialog
      ref={ref} className="detail" aria-label={label} tabIndex={-1} onKeyDown={onKeyDown} onClick={onClick}
      onMouseDown={(e) => { downOnBackdrop.current = e.target === ref.current; }}
      onCancel={(e) => { e.preventDefault(); onClose(); }}
      // A late `close` event for a dialog that has been shown again is not a close.
      onClose={() => { if (ref.current && !ref.current.open) onClose(); }}
    >
      <div className="dbox">
        <div className="dbar">
          {lead}
          <span className="spacer" />
          {nav}
          <button type="button" className="iconbtn" onClick={onClose} aria-label="Close details" title="Close (Esc)"><XIcon aria-hidden /></button>
        </div>
        {/* Focusable, so the keyboard can scroll long text even where the browser would not make it so. */}
        <div className="dbody" ref={body} tabIndex={0} role="group" aria-label="Details text">{children}</div>
        {footer && <div className="dfoot">{footer}</div>}
      </div>
    </dialog>
  );
}

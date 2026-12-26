import { type MouseEvent, type ReactNode, type SyntheticEvent, useEffect, useRef } from "react";

export interface ModalDialogProps {
  open: boolean;
  onClose: () => void;
  labelledBy: string;
  className?: string;
  children: ReactNode;
}

export function ModalDialog({ open, onClose, labelledBy, className, children }: ModalDialogProps) {
  const dialogRef = useRef<HTMLDialogElement | null>(null);
  const previousFocusRef = useRef<HTMLElement | null>(null);

  useEffect(() => {
    const el = dialogRef.current;
    if (!open || !el) return;

    previousFocusRef.current =
      document.activeElement instanceof HTMLElement ? document.activeElement : null;

    el.setAttribute("closedby", "any");
    if (typeof el.showModal === "function") {
      if (!el.open) el.showModal();
    } else if (!el.hasAttribute("open")) {
      el.setAttribute("open", "");
    }

    return () => {
      const hadFocusInside = el.contains(document.activeElement);
      if (el.open) {
        if (typeof el.close === "function") {
          el.close();
        } else {
          el.removeAttribute("open");
        }
      }
      const prev = previousFocusRef.current;
      previousFocusRef.current = null;
      if (
        prev?.isConnected &&
        (hadFocusInside ||
          document.activeElement === document.body ||
          document.activeElement === null)
      ) {
        prev.focus();
      }
    };
  }, [open]);

  if (!open) return null;

  const handleCancel = (e: SyntheticEvent<HTMLDialogElement>) => {
    e.preventDefault();
    onClose();
  };

  const handleClick = (e: MouseEvent<HTMLDialogElement>) => {
    const el = dialogRef.current;
    if (!el || e.target !== el) return;
    const rect = el.getBoundingClientRect();
    const hasBox = rect.width > 0 || rect.height > 0;
    const isOutside =
      e.clientX < rect.left ||
      e.clientX > rect.right ||
      e.clientY < rect.top ||
      e.clientY > rect.bottom;
    if (!hasBox || isOutside) {
      onClose();
    }
  };

  return (
    <dialog
      ref={dialogRef}
      aria-labelledby={labelledBy}
      onCancel={handleCancel}
      onClick={handleClick}
      onKeyDown={undefined}
      className={`m-auto max-h-[90dvh] w-[calc(100%-2rem)] overflow-y-auto rounded-xl border border-[var(--win-border)] bg-[var(--win-surface)] p-5 text-[var(--win-text-primary)] shadow-2xl sm:p-6 ${className ?? "max-w-md"}`}
    >
      {children}
    </dialog>
  );
}

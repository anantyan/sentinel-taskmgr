import { useUnlockActionsMutation } from "@/application/hooks/use-auth";
import { type ActionPinValues, actionPinSchema } from "@/domain/schemas/auth.schema";
import { useActionUnlockState, useAuthStore } from "@/presentation/stores/auth.store";
import { useUiStore } from "@/presentation/stores/ui.store";
import { zodResolver } from "@hookform/resolvers/zod";
import { LockKey, LockKeyOpen, ShieldCheck, X } from "@phosphor-icons/react";
import { useEffect, useRef } from "react";
import { useForm } from "react-hook-form";

export function PinUnlockDialog() {
  const open = useUiStore((s) => s.pinModalOpen);
  const setOpen = useUiStore((s) => s.setPinModalOpen);
  const { actionToken, expiresAt } = useActionUnlockState();
  const clearActionUnlock = useAuthStore((s) => s.clearActionUnlock);
  const {
    mutateAsync: unlockMutateAsync,
    reset: resetUnlockMutation,
    isPending: isUnlockPending,
    isError: isUnlockError,
  } = useUnlockActionsMutation();
  const wasOpenRef = useRef(false);

  const {
    register,
    handleSubmit,
    reset,
    setFocus,
    formState: { errors },
  } = useForm<ActionPinValues>({
    resolver: zodResolver(actionPinSchema),
    defaultValues: { pin: "" },
  });

  useEffect(() => {
    if (open) {
      wasOpenRef.current = true;
      const raf = window.requestAnimationFrame(() => setFocus("pin"));
      return () => window.cancelAnimationFrame(raf);
    }

    if (wasOpenRef.current) {
      wasOpenRef.current = false;
      reset({ pin: "" });
      resetUnlockMutation();
    }
  }, [open, reset, resetUnlockMutation, setFocus]);

  useEffect(() => {
    if (!open) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        setOpen(false);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [open, setOpen]);

  if (!open) return null;

  const nowSecs = Math.floor(Date.now() / 1000);
  const isUnlocked = Boolean(actionToken && expiresAt && expiresAt > nowSecs);

  const onSubmit = async (values: ActionPinValues) => {
    try {
      await unlockMutateAsync({ pin: values.pin });
      setOpen(false);
    } catch {
      // Handled via mutation error state
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4 backdrop-blur-[2px]">
      <dialog
        open
        aria-labelledby="pin-dialog-title"
        className="static m-0 max-h-[90dvh] w-full max-w-sm overflow-y-auto rounded-xl border border-[var(--win-border)] bg-[var(--win-surface)] p-5 sm:p-6 text-[var(--win-text-primary)] shadow-2xl"
      >
        <div className="flex items-start justify-between gap-3">
          <div className="flex items-center gap-2.5">
            <div className="flex h-9 w-9 items-center justify-center rounded-md bg-[var(--win-surface-elevated)] text-[var(--win-accent)]">
              {isUnlocked ? (
                <LockKeyOpen size={20} weight="duotone" />
              ) : (
                <LockKey size={20} weight="duotone" />
              )}
            </div>
            <div>
              <h2 id="pin-dialog-title" className="text-sm font-semibold">
                {isUnlocked ? "Safety Lock Terbuka" : "Buka Safety Lock Aksi Destruktif"}
              </h2>
              <p className="text-xs text-[var(--win-text-secondary)]">
                Proteksi End Task, Kill Switch, & Services (5 menit)
              </p>
            </div>
          </div>
          <button
            type="button"
            onClick={() => setOpen(false)}
            aria-label="Tutup dialog PIN"
            className="flex h-8 w-8 items-center justify-center rounded-md text-[var(--win-text-secondary)] hover:bg-[var(--win-surface-elevated)] hover:text-[var(--win-text-primary)]"
          >
            <X size={16} />
          </button>
        </div>

        {isUnlocked ? (
          <div className="mt-4 space-y-4">
            <div className="flex items-center gap-2 rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] p-3 text-xs text-[var(--win-success)]">
              <ShieldCheck size={18} weight="fill" />
              <span>Aksi kontrol OS sedang aktif hingga timer berakhir.</span>
            </div>
            <div className="flex items-center justify-end gap-2">
              <button
                type="button"
                onClick={() => setOpen(false)}
                className="h-9 rounded-md border border-[var(--win-border)] px-3.5 text-xs font-medium hover:bg-[var(--win-surface-elevated)]"
              >
                Tutup
              </button>
              <button
                type="button"
                onClick={() => {
                  clearActionUnlock();
                  setOpen(false);
                }}
                className="h-9 rounded-md bg-[var(--win-danger-bg)] px-3.5 text-xs font-semibold text-[var(--win-danger)] hover:opacity-90"
              >
                Kunci Sekarang
              </button>
            </div>
          </div>
        ) : (
          <form onSubmit={handleSubmit(onSubmit)} className="mt-4 space-y-4">
            <div>
              <label htmlFor="action-pin-input" className="mb-1.5 block text-xs font-medium">
                Action PIN (4–6 digit)
              </label>
              <input
                id="action-pin-input"
                type="password"
                inputMode="numeric"
                autoComplete="one-time-code"
                maxLength={6}
                placeholder="••••"
                {...register("pin")}
                className="font-mono-num h-11 w-full rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] px-3 text-center text-lg tracking-[0.45em] text-[var(--win-text-primary)] outline-none focus:border-[var(--win-accent)]"
              />
              {errors.pin && (
                <p className="mt-1.5 text-xs text-[var(--win-danger)]">{errors.pin.message}</p>
              )}
              {isUnlockError && (
                <p className="mt-1.5 text-xs text-[var(--win-danger)]">
                  PIN tidak valid atau ditolak server.
                </p>
              )}
            </div>

            <div className="flex items-center justify-end gap-2">
              <button
                type="button"
                onClick={() => setOpen(false)}
                className="h-10 rounded-md border border-[var(--win-border)] px-4 text-xs font-medium hover:bg-[var(--win-surface-elevated)]"
              >
                Batal
              </button>
              <button
                type="submit"
                disabled={isUnlockPending}
                className="h-10 rounded-md bg-[var(--win-accent)] px-4 text-xs font-semibold text-[var(--win-accent-fg)] hover:bg-[var(--win-accent-hover)] disabled:opacity-60"
              >
                {isUnlockPending ? "Memverifikasi..." : "Buka Kunci 5 Menit"}
              </button>
            </div>
          </form>
        )}
      </dialog>
    </div>
  );
}

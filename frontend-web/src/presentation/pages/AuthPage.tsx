import {
  useAuthStatusQuery,
  useLoginMutation,
  useSetupMutation,
} from "@/application/hooks/use-auth";
import {
  type LoginFormValues,
  type SetupFormValues,
  loginFormSchema,
  setupFormSchema,
} from "@/domain/schemas/auth.schema";
import { zodResolver } from "@hookform/resolvers/zod";
import { Cpu, Eye, EyeSlash, LockKey, ShieldCheck } from "@phosphor-icons/react";
import { useState } from "react";
import { useForm } from "react-hook-form";

function SetupWizardForm() {
  const setupMutation = useSetupMutation();
  const [showPassword, setShowPassword] = useState(false);

  const {
    register,
    handleSubmit,
    formState: { errors },
  } = useForm<SetupFormValues>({
    resolver: zodResolver(setupFormSchema),
    defaultValues: {
      username: "admin",
      password: "",
      confirmPassword: "",
      actionPin: "",
    },
  });

  const onSubmit = async (values: SetupFormValues) => {
    await setupMutation.mutateAsync({
      username: values.username,
      password: values.password,
      action_pin: values.actionPin,
    });
  };

  return (
    <form onSubmit={handleSubmit(onSubmit)} className="mt-5 space-y-4">
      <div className="rounded-md border border-[var(--win-accent)]/30 bg-[var(--win-accent)]/10 p-3.5 text-xs leading-relaxed text-[var(--win-text-primary)]">
        <strong>First-Run Setup Wizard:</strong> Buat akun Admin dan Action PIN (4–6 digit) yang
        tersimpan aman di SQLite (Argon2id) untuk melindungi kontrol Task Manager jarak jauh.
      </div>

      <div>
        <label htmlFor="setup-username" className="mb-1.5 block text-xs font-medium">
          Username Admin
        </label>
        <input
          id="setup-username"
          type="text"
          autoComplete="username"
          {...register("username")}
          className="h-10 w-full rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] px-3 text-sm outline-none focus:border-[var(--win-accent)]"
        />
        {errors.username && (
          <p className="mt-1 text-xs text-[var(--win-danger)]">{errors.username.message}</p>
        )}
      </div>

      <div>
        <label htmlFor="setup-password" className="mb-1.5 block text-xs font-medium">
          Password
        </label>
        <div className="relative">
          <input
            id="setup-password"
            type={showPassword ? "text" : "password"}
            autoComplete="new-password"
            {...register("password")}
            className="h-10 w-full rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] pr-10 pl-3 text-sm outline-none focus:border-[var(--win-accent)]"
          />
          <button
            type="button"
            onClick={() => setShowPassword((v) => !v)}
            aria-label="Toggle password visibility"
            className="absolute top-1.5 right-2 flex h-7 w-7 items-center justify-center text-[var(--win-text-secondary)]"
          >
            {showPassword ? <EyeSlash size={16} /> : <Eye size={16} />}
          </button>
        </div>
        {errors.password && (
          <p className="mt-1 text-xs text-[var(--win-danger)]">{errors.password.message}</p>
        )}
      </div>

      <div>
        <label htmlFor="setup-confirm-password" className="mb-1.5 block text-xs font-medium">
          Konfirmasi Password
        </label>
        <input
          id="setup-confirm-password"
          type={showPassword ? "text" : "password"}
          autoComplete="new-password"
          {...register("confirmPassword")}
          className="h-10 w-full rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] px-3 text-sm outline-none focus:border-[var(--win-accent)]"
        />
        {errors.confirmPassword && (
          <p className="mt-1 text-xs text-[var(--win-danger)]">{errors.confirmPassword.message}</p>
        )}
      </div>

      <div>
        <label htmlFor="setup-pin" className="mb-1.5 block text-xs font-medium">
          Action PIN Safety Lock (4–6 digit angka)
        </label>
        <div className="relative">
          <LockKey
            size={16}
            className="pointer-events-none absolute top-3 left-3 text-[var(--win-text-secondary)]"
          />
          <input
            id="setup-pin"
            type="password"
            inputMode="numeric"
            maxLength={6}
            placeholder="Contoh: 2580"
            {...register("actionPin")}
            className="font-mono-num h-10 w-full rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] pr-3 pl-9 text-sm tracking-widest outline-none focus:border-[var(--win-accent)]"
          />
        </div>
        {errors.actionPin && (
          <p className="mt-1 text-xs text-[var(--win-danger)]">{errors.actionPin.message}</p>
        )}
      </div>

      {setupMutation.isError && (
        <p className="rounded-md bg-[var(--win-danger-bg)] p-2.5 text-xs text-[var(--win-danger)]">
          Gagal menyelesaikan setup awal. Periksa kembali input Anda.
        </p>
      )}

      <button
        type="submit"
        disabled={setupMutation.isPending}
        className="flex h-10 w-full items-center justify-center gap-2 rounded-md bg-[var(--win-accent)] text-sm font-semibold text-[var(--win-accent-fg)] hover:bg-[var(--win-accent-hover)] disabled:opacity-60"
      >
        <ShieldCheck size={18} weight="fill" />
        <span>{setupMutation.isPending ? "Menyimpan Konfigurasi..." : "Buat Admin & Masuk"}</span>
      </button>
    </form>
  );
}

function LoginForm() {
  const loginMutation = useLoginMutation();
  const [showPassword, setShowPassword] = useState(false);

  const {
    register,
    handleSubmit,
    formState: { errors },
  } = useForm<LoginFormValues>({
    resolver: zodResolver(loginFormSchema),
    defaultValues: { username: "", password: "" },
  });

  const onSubmit = async (values: LoginFormValues) => {
    await loginMutation.mutateAsync(values);
  };

  return (
    <form onSubmit={handleSubmit(onSubmit)} className="mt-5 space-y-4">
      <div>
        <label htmlFor="login-username" className="mb-1.5 block text-xs font-medium">
          Username
        </label>
        <input
          id="login-username"
          type="text"
          autoComplete="username"
          {...register("username")}
          className="h-10 w-full rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] px-3 text-sm outline-none focus:border-[var(--win-accent)]"
        />
        {errors.username && (
          <p className="mt-1 text-xs text-[var(--win-danger)]">{errors.username.message}</p>
        )}
      </div>

      <div>
        <label htmlFor="login-password" className="mb-1.5 block text-xs font-medium">
          Password
        </label>
        <div className="relative">
          <input
            id="login-password"
            type={showPassword ? "text" : "password"}
            autoComplete="current-password"
            {...register("password")}
            className="h-10 w-full rounded-md border border-[var(--win-border)] bg-[var(--win-surface-subtle)] pr-10 pl-3 text-sm outline-none focus:border-[var(--win-accent)]"
          />
          <button
            type="button"
            onClick={() => setShowPassword((v) => !v)}
            aria-label="Toggle password visibility"
            className="absolute top-1.5 right-2 flex h-7 w-7 items-center justify-center text-[var(--win-text-secondary)]"
          >
            {showPassword ? <EyeSlash size={16} /> : <Eye size={16} />}
          </button>
        </div>
        {errors.password && (
          <p className="mt-1 text-xs text-[var(--win-danger)]">{errors.password.message}</p>
        )}
      </div>

      {loginMutation.isError && (
        <p className="rounded-md bg-[var(--win-danger-bg)] p-2.5 text-xs text-[var(--win-danger)]">
          Username atau password tidak sesuai.
        </p>
      )}

      <button
        type="submit"
        disabled={loginMutation.isPending}
        className="h-10 w-full rounded-md bg-[var(--win-accent)] text-sm font-semibold text-[var(--win-accent-fg)] hover:bg-[var(--win-accent-hover)] disabled:opacity-60"
      >
        {loginMutation.isPending ? "Memverifikasi..." : "Masuk ke Task Manager"}
      </button>
    </form>
  );
}

export function AuthPage({ forcedInitialized }: { forcedInitialized?: boolean } = {}) {
  const statusQuery = useAuthStatusQuery();

  const initialized =
    forcedInitialized !== undefined ? forcedInitialized : statusQuery.data?.initialized;

  return (
    <div className="flex min-h-[100dvh] items-center justify-center bg-[var(--win-bg)] p-4 sm:p-6 text-[var(--win-text-primary)]">
      <section className="w-full max-w-md rounded-xl border border-[var(--win-border)] bg-[var(--win-surface)] p-6 sm:p-7 shadow-2xl">
        <div className="flex items-center gap-3">
          <div className="flex h-11 w-11 items-center justify-center rounded-lg bg-[var(--win-accent)]/15 text-[var(--win-accent)]">
            <Cpu size={24} weight="duotone" />
          </div>
          <div>
            <h1 className="text-base font-bold tracking-tight">Sentinel Task Manager</h1>
            <p className="text-xs text-[var(--win-text-secondary)]">
              Self-Hosted 1:1 Windows 11 Remote Control
            </p>
          </div>
        </div>

        {initialized === undefined ? (
          <div className="mt-6 space-y-3 py-6 text-center text-xs text-[var(--win-text-secondary)]">
            Memeriksa status inisialisasi node lokal...
          </div>
        ) : initialized ? (
          <LoginForm />
        ) : (
          <SetupWizardForm />
        )}
      </section>
    </div>
  );
}

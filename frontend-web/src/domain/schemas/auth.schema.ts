import { z } from "zod";

export const setupFormSchema = z
  .object({
    username: z
      .string()
      .trim()
      .min(3, "Username minimal 3 karakter")
      .max(32, "Username maksimal 32 karakter"),
    password: z.string().min(8, "Password minimal 8 karakter").max(128, "Password terlalu panjang"),
    confirmPassword: z.string().min(1, "Konfirmasi password wajib diisi"),
    actionPin: z.string().regex(/^\d{4,6}$/, "Action PIN harus 4 sampai 6 digit angka"),
  })
  .refine((data) => data.password === data.confirmPassword, {
    path: ["confirmPassword"],
    message: "Konfirmasi password tidak cocok",
  });

export type SetupFormValues = z.infer<typeof setupFormSchema>;

export const loginFormSchema = z.object({
  username: z.string().trim().min(1, "Username wajib diisi"),
  password: z.string().min(1, "Password wajib diisi"),
});

export type LoginFormValues = z.infer<typeof loginFormSchema>;

export const actionPinSchema = z.object({
  pin: z.string().regex(/^\d{4,6}$/, "Masukkan 4–6 digit PIN angka"),
});

export type ActionPinValues = z.infer<typeof actionPinSchema>;

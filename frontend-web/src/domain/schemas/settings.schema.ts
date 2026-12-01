import { z } from "zod";

export const pcProfileSchema = z
  .object({
    name: z
      .string()
      .trim()
      .min(2, "Nama PC minimal 2 karakter")
      .max(64, "Nama PC maksimal 64 karakter"),
    mode: z.enum(["direct", "reverse"]),
    endpoint_url: z.string().trim().optional(),
    token: z.string().trim().optional(),
    rustdesk_id: z.string().trim().max(32, "RustDesk ID maksimal 32 karakter").optional(),
  })
  .superRefine((val, ctx) => {
    if (val.mode === "direct") {
      const url = val.endpoint_url?.trim() ?? "";
      if (!/^https?:\/\/.+/i.test(url)) {
        ctx.addIssue({
          code: z.ZodIssueCode.custom,
          path: ["endpoint_url"],
          message: "Mode Direct Pull wajib URL http:// atau https:// (LAN / Tailscale)",
        });
      }
    }
  });

export type PcProfileFormValues = z.infer<typeof pcProfileSchema>;

export const changePinSchema = z
  .object({
    current_pin: z.string().regex(/^\d{4,6}$/, "PIN saat ini harus 4–6 digit angka"),
    new_pin: z.string().regex(/^\d{4,6}$/, "PIN baru harus 4–6 digit angka"),
    confirm_pin: z.string().min(4, "Konfirmasi PIN wajib diisi"),
  })
  .refine((data) => data.new_pin === data.confirm_pin, {
    path: ["confirm_pin"],
    message: "Konfirmasi PIN baru tidak cocok",
  });

export type ChangePinFormValues = z.infer<typeof changePinSchema>;

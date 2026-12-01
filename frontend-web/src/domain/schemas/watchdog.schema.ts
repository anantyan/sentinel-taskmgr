import { z } from "zod";

export const createRuleSchema = z.object({
  name: z.string().trim().min(2, "Nama rule minimal 2 karakter").max(60),
  metric: z.enum(["process_cpu", "process_ram_mb", "total_cpu", "total_ram_pct"]),
  threshold: z.number().positive("Threshold harus lebih dari 0"),
  duration_secs: z.number().int().min(1, "Durasi minimal 1 detik"),
  process_pattern: z.string().trim().max(64).optional(),
  action: z.enum(["alert", "throttle", "suspend", "kill", "kill_tree"]),
  cooldown_secs: z.number().int().min(5, "Cooldown minimal 5 detik"),
});

export type CreateRuleValues = z.infer<typeof createRuleSchema>;

export const addWhitelistSchema = z.object({
  process_name: z.string().trim().min(1, "Nama executable wajib diisi").max(80),
  reason: z.string().trim().max(120).optional(),
});

export type AddWhitelistValues = z.infer<typeof addWhitelistSchema>;

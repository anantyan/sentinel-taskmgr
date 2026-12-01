import { AuthPage } from "@/presentation/pages/AuthPage";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";

function renderWithQuery(ui: React.ReactElement) {
  const qc = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(<QueryClientProvider client={qc}>{ui}</QueryClientProvider>);
}

describe("AuthPage", () => {
  it("renders First-Run Setup Wizard when uninitialized and validates mismatched passwords", async () => {
    renderWithQuery(<AuthPage forcedInitialized={false} />);

    expect(screen.getByText(/First-Run Setup Wizard/i)).toBeInTheDocument();
    expect(screen.getByLabelText(/Username Admin/i)).toBeInTheDocument();
    expect(screen.getByLabelText(/Action PIN Safety Lock/i)).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText(/^Password$/i), {
      target: { value: "Password123!" },
    });
    fireEvent.change(screen.getByLabelText(/Konfirmasi Password/i), {
      target: { value: "Different123!" },
    });
    fireEvent.change(screen.getByLabelText(/Action PIN Safety Lock/i), {
      target: { value: "12" },
    });

    fireEvent.click(screen.getByRole("button", { name: /Buat Admin & Masuk/i }));

    await waitFor(() => {
      expect(screen.getByText(/Konfirmasi password tidak cocok/i)).toBeInTheDocument();
      expect(screen.getByText(/Action PIN harus 4 sampai 6 digit angka/i)).toBeInTheDocument();
    });
  });

  it("renders Login form when instance is already initialized", () => {
    renderWithQuery(<AuthPage forcedInitialized={true} />);

    expect(screen.queryByText(/First-Run Setup Wizard/i)).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Masuk ke Task Manager/i })).toBeInTheDocument();
  });
});

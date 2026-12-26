import { ModalDialog } from "@/presentation/components/common/ModalDialog";
import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

describe("ModalDialog", () => {
  it("renders nothing when closed", () => {
    render(
      <ModalDialog open={false} onClose={vi.fn()} labelledBy="test-dialog-title">
        <h2 id="test-dialog-title">Hidden Dialog</h2>
      </ModalDialog>,
    );

    expect(screen.queryByText("Hidden Dialog")).not.toBeInTheDocument();
  });

  it("renders accessible native dialog semantics when open and supports jsdom fallback", () => {
    render(
      <ModalDialog open onClose={vi.fn()} labelledBy="test-dialog-title">
        <h2 id="test-dialog-title">Confirm Action</h2>
        <button type="button">OK</button>
      </ModalDialog>,
    );

    const dialog = screen.getByRole("dialog", { name: "Confirm Action" });
    expect(dialog).toBeInTheDocument();
    expect(dialog).toHaveAttribute("open");
    expect(dialog).toHaveAttribute("closedby", "any");
  });

  it("calls onClose on cancel event (Escape) and prevents default close mismatch", () => {
    const onClose = vi.fn();
    render(
      <ModalDialog open onClose={onClose} labelledBy="test-dialog-title">
        <h2 id="test-dialog-title">Escape Dialog</h2>
      </ModalDialog>,
    );

    const dialog = screen.getByRole("dialog", { name: "Escape Dialog" });
    const cancelEvent = new Event("cancel", { cancelable: true });
    dialog.dispatchEvent(cancelEvent);

    expect(cancelEvent.defaultPrevented).toBe(true);
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("calls onClose on backdrop click but ignores clicks inside dialog content", () => {
    const onClose = vi.fn();
    render(
      <ModalDialog open onClose={onClose} labelledBy="test-dialog-title">
        <h2 id="test-dialog-title">Backdrop Dialog</h2>
        <button type="button">Inside Button</button>
      </ModalDialog>,
    );

    fireEvent.click(screen.getByRole("button", { name: "Inside Button" }));
    expect(onClose).not.toHaveBeenCalled();

    const dialog = screen.getByRole("dialog", { name: "Backdrop Dialog" });
    fireEvent.click(dialog);
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("calls showModal/close when native API exists and restores focus on close", () => {
    const trigger = document.createElement("button");
    trigger.textContent = "Open";
    document.body.appendChild(trigger);
    trigger.focus();

    const showModalSpy = vi.fn(function (this: HTMLDialogElement) {
      this.setAttribute("open", "");
    });
    const closeSpy = vi.fn(function (this: HTMLDialogElement) {
      this.removeAttribute("open");
    });

    const origShowModal = HTMLDialogElement.prototype.showModal;
    const origClose = HTMLDialogElement.prototype.close;
    HTMLDialogElement.prototype.showModal = showModalSpy;
    HTMLDialogElement.prototype.close = closeSpy;

    try {
      const { rerender } = render(
        <ModalDialog open onClose={vi.fn()} labelledBy="native-title">
          <h2 id="native-title">Native Modal</h2>
          <button type="button">Inner</button>
        </ModalDialog>,
      );

      expect(showModalSpy).toHaveBeenCalledTimes(1);
      screen.getByRole("button", { name: "Inner" }).focus();

      rerender(
        <ModalDialog open={false} onClose={vi.fn()} labelledBy="native-title">
          <h2 id="native-title">Native Modal</h2>
          <button type="button">Inner</button>
        </ModalDialog>,
      );

      expect(closeSpy).toHaveBeenCalledTimes(1);
      expect(document.activeElement).toBe(trigger);
    } finally {
      HTMLDialogElement.prototype.showModal = origShowModal;
      HTMLDialogElement.prototype.close = origClose;
      trigger.remove();
    }
  });
});

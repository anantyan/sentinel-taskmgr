import { useEffect, useRef } from "react";

export interface LiveCanvasChartProps {
  values: number[];
  secondaryValues?: number[];
  maxValue?: number;
  color: string;
  secondaryColor?: string;
  height: number;
  showGrid?: boolean;
  ariaLabel?: string;
}

const FIXED_WINDOW = 60;

export function LiveCanvasChart({
  values,
  secondaryValues,
  maxValue = 100,
  color,
  secondaryColor,
  height,
  showGrid = true,
  ariaLabel,
}: LiveCanvasChartProps) {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const widthRef = useRef<number>(280);

  useEffect(() => {
    const container = containerRef.current;
    const canvas = canvasRef.current;
    if (!container || !canvas) return;

    const draw = () => {
      const width = Math.max(40, widthRef.current || container.clientWidth || 280);
      const dpr = window.devicePixelRatio || 1;
      canvas.width = Math.floor(width * dpr);
      canvas.height = Math.floor(height * dpr);
      canvas.style.width = `${width}px`;
      canvas.style.height = `${height}px`;

      const ctx = canvas.getContext("2d");
      if (!ctx) return;

      ctx.save();
      ctx.scale(dpr, dpr);
      ctx.clearRect(0, 0, width, height);

      if (showGrid) {
        const isDark = document.documentElement.classList.contains("dark");
        ctx.strokeStyle = isDark ? "rgba(255,255,255,0.08)" : "rgba(0,0,0,0.08)";
        ctx.lineWidth = 1;

        for (let i = 1; i < 4; i++) {
          const y = Math.round((height / 4) * i) + 0.5;
          ctx.beginPath();
          ctx.moveTo(0, y);
          ctx.lineTo(width, y);
          ctx.stroke();
        }
        for (let i = 1; i < 6; i++) {
          const x = Math.round((width / 6) * i) + 0.5;
          ctx.beginPath();
          ctx.moveTo(x, 0);
          ctx.lineTo(x, height);
          ctx.stroke();
        }
      }

      const safeMax = maxValue > 0 ? maxValue : 1;
      const drawSeries = (series: number[], strokeColor: string, dashed: boolean) => {
        if (series.length === 0) return;
        const slice = series.slice(-FIXED_WINDOW);
        const startSlot = FIXED_WINDOW - slice.length;
        const stepX = width / (FIXED_WINDOW - 1);

        ctx.save();
        if (dashed) {
          ctx.setLineDash([4, 3]);
        }

        ctx.beginPath();
        for (let i = 0; i < slice.length; i++) {
          const raw = slice[i] ?? 0;
          const clamped = Math.max(0, Math.min(safeMax, raw));
          const x = (startSlot + i) * stepX;
          const y = height - (clamped / safeMax) * (height - 2) - 1;
          if (i === 0) {
            ctx.moveTo(x, y);
          } else {
            ctx.lineTo(x, y);
          }
        }
        ctx.strokeStyle = strokeColor;
        ctx.lineWidth = 1.6;
        ctx.lineJoin = "round";
        ctx.stroke();

        if (!dashed && slice.length >= 1) {
          const firstX = startSlot * stepX;
          const lastX = (startSlot + slice.length - 1) * stepX;
          ctx.lineTo(lastX, height);
          ctx.lineTo(firstX, height);
          ctx.closePath();
          ctx.globalAlpha = 0.18;
          ctx.fillStyle = strokeColor;
          ctx.fill();
        }
        ctx.restore();
      };

      drawSeries(values, color, false);
      if (secondaryValues && secondaryColor) {
        drawSeries(secondaryValues, secondaryColor, true);
      }

      ctx.restore();
    };

    const observer =
      typeof ResizeObserver !== "undefined"
        ? new ResizeObserver((entries) => {
            const entry = entries[0];
            if (entry) {
              widthRef.current = entry.contentRect.width;
              draw();
            }
          })
        : null;

    widthRef.current = container.clientWidth || 280;
    observer?.observe(container);
    draw();

    return () => {
      observer?.disconnect();
    };
  }, [values, secondaryValues, maxValue, color, secondaryColor, height, showGrid]);

  return (
    <div ref={containerRef} className="w-full overflow-hidden" style={{ height }}>
      <canvas
        ref={canvasRef}
        role={ariaLabel ? "img" : undefined}
        aria-label={ariaLabel}
        className="block h-full w-full"
      />
    </div>
  );
}

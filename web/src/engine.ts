import { checkpointsFor } from "./calibration";
import type { Params } from "./params";
import type { FromWorker, ToWorker } from "./protocol";

/** Runs at most one simulation at a time and skips inputs that went stale. */
export class Engine {
  private worker: Worker;
  private busy = true;
  private queued: Params | null = null;
  private regime: { level: number; seed: number } | null = null;

  constructor(private readonly listen: (message: FromWorker) => void) {
    this.worker = this.open();
  }

  /** Ask for a simulation. Only the newest waiting request runs. */
  request(params: Params): void {
    this.queued = params;
    this.pump();
  }

  /** Ask for the regime-shift experiment, which depends on two inputs only. */
  requestRegime(level: number, seed: number): void {
    this.regime = { level, seed };
    this.pump();
  }

  /** Replace the worker after a failure. */
  restart(): void {
    this.worker.terminate();
    this.busy = true;
    this.worker = this.open();
  }

  private open(): Worker {
    const worker = new Worker(new URL("./worker.ts", import.meta.url), { type: "module" });
    worker.addEventListener("message", (event: MessageEvent<FromWorker>) => {
      this.busy = false;
      this.listen(event.data);
      this.pump();
    });
    worker.addEventListener("error", (event: ErrorEvent) => {
      this.listen({ kind: "error", message: event.message || "The engine failed to load" });
    });
    return worker;
  }

  private pump(): void {
    if (this.busy) {
      return;
    }
    const message = this.next();
    if (message === null) {
      return;
    }
    this.busy = true;
    this.worker.postMessage(message);
  }

  private next(): ToWorker | null {
    if (this.queued !== null) {
      const params = this.queued;
      this.queued = null;
      return { kind: "simulate", params, checkpoints: checkpointsFor(params) };
    }
    if (this.regime !== null) {
      const message: ToWorker = { kind: "regime", ...this.regime };
      this.regime = null;
      return message;
    }
    return null;
  }
}

// A fake clock like test/pretend/clock.ts whose "let async work finish" step is the caller's: over loopback HTTP a
// request's answer comes back on a socket, not a promise callback, so setImmediate alone would let time run ahead of
// it. The differential runner passes a settle that also waits for every request in flight.
import type { Clock, TimerHandle } from "../../src/engine/clock";

interface Timer {
  id: number;
  at: number;
  fn: () => void;
}

const immediate = () => new Promise<void>((resolve) => setImmediate(resolve));

export class StepClock implements Clock {
  private timers: Timer[] = [];
  private nextId = 1;

  constructor(
    private time: number,
    private readonly settle: () => Promise<void> = immediate,
  ) {}

  now(): number {
    return this.time;
  }

  setTimeout(fn: () => void, ms: number): TimerHandle {
    const timer = { id: this.nextId++, at: this.time + Math.max(0, ms), fn };
    this.timers.push(timer);
    return { id: timer.id };
  }

  clearTimeout(handle: TimerHandle): void {
    const id = (handle as { id: number }).id;
    this.timers = this.timers.filter((t) => t.id !== id);
  }

  /** Moves time forward, firing every timer that comes due on the way, each after the work before it has finished. */
  async advance(ms: number): Promise<void> {
    const target = this.time + ms;
    await this.settle();
    for (;;) {
      const due = this.timers.filter((t) => t.at <= target).sort((a, b) => a.at - b.at || a.id - b.id)[0];
      if (!due) break;
      this.timers = this.timers.filter((t) => t !== due);
      this.time = due.at;
      due.fn();
      await this.settle();
    }
    this.time = target;
    await this.settle();
  }
}

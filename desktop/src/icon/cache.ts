const MOST_KEPT = 1000;
const MOST_AT_ONCE = 4;
/** What had no icon may only have taken too long, and is asked again after this time. */
const AGAIN_MS = 60_000;

interface Making {
  key: string;
  icon: Promise<string | null>;
  /** Those who still want it. */
  waiting: number;
  start: () => Promise<void>;
  drop: () => void;
}

/** Icons by key, as addresses of pictures. `make` and `release` belong together: an address holds its picture until then. */
export class IconCache {
  /** The ones used last come last. */
  private readonly kept = new Map<string, { url: string | null; until: number }>();
  private readonly making = new Map<string, Making>();
  private readonly queue: Making[] = [];
  private busy = 0;

  constructor(
    private readonly make: (bytes: ArrayBuffer) => string,
    private readonly release: (url: string) => void,
    private readonly most = MOST_KEPT,
  ) {}

  /** `null` when there is no icon, and `undefined` when nobody asked yet. */
  known(key: string): string | null | undefined {
    const icon = this.kept.get(key);
    if (!icon) return undefined;
    if (icon.until < Date.now()) {
      this.kept.delete(key);
      return undefined;
    }
    this.kept.delete(key);
    this.kept.set(key, icon);
    return icon.url;
  }

  /** Gets an icon with `load`, once for all who want the same. `signal` ends the wait: what nobody waits for is not begun. */
  get(key: string, load: () => Promise<ArrayBuffer>, signal: AbortSignal): Promise<string | null> {
    const known = this.known(key);
    if (known !== undefined) return Promise.resolve(known);
    const making = this.making.get(key) ?? this.add(key, load);
    making.waiting++;
    signal.addEventListener('abort', () => {
      const at = --making.waiting > 0 ? -1 : this.queue.indexOf(making);
      if (at < 0) return;
      this.queue.splice(at, 1);
      making.drop();
    });
    this.next();
    return making.icon;
  }

  /** Its picture could not be shown. */
  spoil(key: string) {
    this.keep(key, null);
  }

  private add(key: string, load: () => Promise<ArrayBuffer>): Making {
    let tell: (url: string | null) => void = () => undefined;
    const icon = new Promise<string | null>((resolve) => (tell = resolve));
    const end = (url: string | null) => {
      this.making.delete(key);
      tell(url);
    };
    const start = async () => {
      let url: string | null = null;
      try {
        const bytes = await load();
        if (bytes.byteLength > 0) url = this.make(bytes);
      } catch {
        // The sign of UniView stays.
      }
      this.keep(key, url);
      end(url);
    };
    const making: Making = { key, icon, waiting: 0, start, drop: () => end(null) };
    this.making.set(key, making);
    this.queue.push(making);
    return making;
  }

  private next() {
    while (this.busy < MOST_AT_ONCE && this.queue.length) {
      this.busy++;
      void this.queue.shift()!.start().finally(() => {
        this.busy--;
        this.next();
      });
    }
  }

  private keep(key: string, url: string | null) {
    const before = this.kept.get(key)?.url;
    if (before && before !== url) this.release(before);
    this.kept.delete(key);
    this.kept.set(key, { url, until: url ? Infinity : Date.now() + AGAIN_MS });
    for (const [old, icon] of this.kept) {
      if (this.kept.size <= this.most) break;
      this.kept.delete(old);
      if (icon.url) this.release(icon.url);
    }
  }
}

/** Sizes that icons are drawn in. Others would only be blurred ones of these. */
const SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256];

/** How many pixels an icon needs that is so large in the page. */
export const pixelsFor = (size: number, ratio: number) => SIZES.find((one) => one >= Math.round(size * ratio)) ?? 256;

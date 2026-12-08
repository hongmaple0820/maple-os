/**
 * @fileoverview Bounded circular buffers for Magpie Deck (@magpie-deck/core).
 * Prevents unbounded array memory growth in long-running daemon sessions.
 */

/**
 * Fixed-capacity circular object buffer with O(1) push and chronological snapshot.
 */
export class RingBuffer {
  #buffer;
  #capacity;
  #head = 0;
  #size = 0;
  #totalPushed = 0;

  /**
   * @param {number} [capacity=256]
   */
  constructor(capacity = 256) {
    if (!Number.isInteger(capacity) || capacity <= 0) {
      throw new RangeError(`RingBuffer capacity must be a positive integer (got ${capacity})`);
    }
    this.#capacity = capacity;
    this.#buffer = new Array(capacity);
  }

  get capacity() {
    return this.#capacity;
  }

  get size() {
    return this.#size;
  }

  get totalPushed() {
    return this.#totalPushed;
  }

  /**
   * Push an item into the ring buffer, overwriting the oldest item if full.
   * @param {unknown} item
   */
  push(item) {
    const writeIdx = (this.#head + this.#size) % this.#capacity;
    if (this.#size < this.#capacity) {
      this.#buffer[writeIdx] = item;
      this.#size += 1;
    } else {
      this.#buffer[this.#head] = item;
      this.#head = (this.#head + 1) % this.#capacity;
    }
    this.#totalPushed += 1;
  }

  /**
   * Return items in chronological order (oldest -> newest).
   * @returns {unknown[]}
   */
  snapshot() {
    const out = new Array(this.#size);
    for (let i = 0; i < this.#size; i += 1) {
      out[i] = this.#buffer[(this.#head + i) % this.#capacity];
    }
    return out;
  }

  /**
   * Return up to the latest `limit` items in chronological order.
   * @param {number} [limit]
   * @returns {unknown[]}
   */
  latest(limit = this.#size) {
    if (!Number.isInteger(limit) || limit <= 0) return [];
    const count = Math.min(limit, this.#size);
    const start = this.#size - count;
    const out = new Array(count);
    for (let i = 0; i < count; i += 1) {
      out[i] = this.#buffer[(this.#head + start + i) % this.#capacity];
    }
    return out;
  }

  clear() {
    this.#buffer.fill(undefined);
    this.#head = 0;
    this.#size = 0;
  }
}

/**
 * Fixed-capacity numeric ring buffer backed by Float64Array.
 * Zero heap object allocation on push.
 */
export class NumericRingBuffer {
  #data;
  #capacity;
  #head = 0;
  #size = 0;
  #totalPushed = 0;

  /**
   * @param {number} [capacity=256]
   */
  constructor(capacity = 256) {
    if (!Number.isInteger(capacity) || capacity <= 0) {
      throw new RangeError(`NumericRingBuffer capacity must be a positive integer (got ${capacity})`);
    }
    this.#capacity = capacity;
    this.#data = new Float64Array(capacity);
  }

  get capacity() {
    return this.#capacity;
  }

  get size() {
    return this.#size;
  }

  get totalPushed() {
    return this.#totalPushed;
  }

  /**
   * Push a finite number into the buffer.
   * @param {number} value
   */
  push(value) {
    if (typeof value !== "number" || !Number.isFinite(value)) {
      throw new TypeError(`NumericRingBuffer requires a finite number (got ${String(value)})`);
    }
    const writeIdx = (this.#head + this.#size) % this.#capacity;
    if (this.#size < this.#capacity) {
      this.#data[writeIdx] = value;
      this.#size += 1;
    } else {
      this.#data[this.#head] = value;
      this.#head = (this.#head + 1) % this.#capacity;
    }
    this.#totalPushed += 1;
  }

  /**
   * Return a Float64Array copy in chronological order (oldest -> newest).
   * @returns {Float64Array}
   */
  snapshot() {
    const out = new Float64Array(this.#size);
    for (let i = 0; i < this.#size; i += 1) {
      out[i] = this.#data[(this.#head + i) % this.#capacity];
    }
    return out;
  }

  /**
   * Compute summary statistics over the current buffered window.
   * @returns {{ count: number, min: number | null, max: number | null, avg: number | null, p95: number | null }}
   */
  stats() {
    if (this.#size === 0) {
      return { count: 0, min: null, max: null, avg: null, p95: null };
    }
    const sorted = Array.from(this.snapshot()).sort((a, b) => a - b);
    let sum = 0;
    for (let i = 0; i < sorted.length; i += 1) {
      sum += sorted[i];
    }
    const p95Idx = Math.min(sorted.length - 1, Math.ceil(sorted.length * 0.95) - 1);
    return {
      count: this.#size,
      min: sorted[0],
      max: sorted[sorted.length - 1],
      avg: sum / this.#size,
      p95: sorted[p95Idx],
    };
  }

  clear() {
    this.#data.fill(0);
    this.#head = 0;
    this.#size = 0;
  }
}

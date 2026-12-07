declare module "vrchat-fast-heart/osc" {
  interface OscMessage {
    /** OSC address beginning with a slash. The configured BPM address is reserved. */
    path: string;
    /**
     * Arguments in wire order. Whole numbers in the signed 32-bit range are OSC ints.
     * Other finite numbers in the float32 range are OSC floats.
     */
    params: (number | string | boolean)[];
  }

  interface OscContext {
    /** Current heart rate in beats per minute. */
    bpm: number;
    /** Up to 16 readings, oldest first, including the current reading. */
    bpm_history: number[];
    /**
     * Queues a message for the configured OSC target during the current run.
     * Each run can queue up to 32 messages with up to 32 arguments each and
     * 8,192 UTF-16 code units across all paths and strings.
     */
    send_osc(message: OscMessage): void;
  }
}

import { api } from "./tauriBridge";

/**
 * WebAudio PCM streamer used on Android (and optionally on desktop UI recording).
 * Captures mono float32 PCM from the device microphone and streams chunks directly
 * to the native Rust TinyASR engine for either quick dictation or live sessions.
 */
export class WebAudioStreamer {
  private stream: MediaStream | null = null;
  private ctx: AudioContext | null = null;
  private processor: ScriptProcessorNode | null = null;
  private source: MediaStreamAudioSourceNode | null = null;
  private active = false;

  async start(target: "dictation" | "meeting" = "dictation"): Promise<void> {
    if (this.active) return;
    if (!navigator.mediaDevices?.getUserMedia) {
      throw new Error("El micrófono no está disponible en este entorno.");
    }

    const stream = await navigator.mediaDevices.getUserMedia({
      audio: {
        channelCount: 1,
        echoCancellation: false,
        noiseSuppression: false,
        autoGainControl: true,
      },
      video: false,
    });

    let ctx: AudioContext;
    try {
      ctx = new AudioContext({ sampleRate: 16000 });
    } catch {
      ctx = new AudioContext();
    }
    if (ctx.state === "suspended") {
      await ctx.resume();
    }
    const source = ctx.createMediaStreamSource(stream);
    const processor = ctx.createScriptProcessor(4096, 1, 1);
    const silentSink = ctx.createGain();
    silentSink.gain.value = 0;

    this.stream = stream;
    this.ctx = ctx;
    this.source = source;
    this.processor = processor;
    this.active = true;

    const rate = Math.round(ctx.sampleRate);
    processor.onaudioprocess = (ev) => {
      if (!this.active) return;
      const input = ev.inputBuffer.getChannelData(0);
      const samples = Array.from(input);
      if (target === "meeting") {
        void api.pushMeetingPcmChunk(samples, rate);
      } else {
        void api.pushPcmChunk(samples, rate);
      }
    };

    source.connect(processor);
    processor.connect(silentSink);
    silentSink.connect(ctx.destination);
  }

  async stop(): Promise<void> {
    this.active = false;
    try {
      this.processor?.disconnect();
      this.source?.disconnect();
      this.stream?.getTracks().forEach((t) => t.stop());
      await this.ctx?.close();
    } catch {
      // Ignore cleanup errors
    } finally {
      this.processor = null;
      this.source = null;
      this.stream = null;
      this.ctx = null;
    }
  }
}

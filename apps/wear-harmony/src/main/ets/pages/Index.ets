import { wearEngine } from '@kit.WearEngine';
import { vibrator } from '@kit.SensorServiceKit';
import {
  buildHarmonyDecision,
  decodeHarmonyFrame,
  HarmonyAsk,
  MORSE_PATTERNS,
} from '../common/WearProtocol';

@Entry
@Component
struct MagpieHarmonyIndex {
  @State busy: number = 0;
  @State qMinLabel: string = '—';
  @State pendingAsk: HarmonyAsk | null = null;
  @State statusMsg: string = 'Wear Engine Ready';
  private activeTimers: number[] = [];

  private clearMorseTimers(): void {
    for (const tid of this.activeTimers) {
      clearTimeout(tid);
    }
    this.activeTimers = [];
  }

  private playMorseWaveform(waveform: string): void {
    this.clearMorseTimers();
    const pattern = MORSE_PATTERNS[waveform] ?? MORSE_PATTERNS['task-completed'];
    let offsetMs = 0;
    for (let i = 0; i < pattern.length; i++) {
      const segMs = pattern[i];
      if (i % 2 === 0) {
        const triggerPulse = () => {
          try {
            vibrator.startVibration({ type: 'time', duration: segMs }, { id: 0, usage: 'notification' });
          } catch {
            // Ignore when vibrator permission unavailable
          }
        };
        if (offsetMs === 0) {
          triggerPulse();
        } else {
          this.activeTimers.push(setTimeout(triggerPulse, offsetMs) as unknown as number);
        }
      }
      offsetMs += segMs;
    }
  }

  aboutToDisappear(): void {
    this.clearMorseTimers();
  }

  aboutToAppear(): void {
    try {
      const p2pClient = wearEngine.getP2pClient(getContext(this));
      p2pClient.registerMessageReceiver((payload: Uint8Array) => {
        const text = new TextDecoder().decode(payload);
        const frame = decodeHarmonyFrame(text);
        this.busy = frame.busy;
        this.qMinLabel = frame.qMin === 255 ? '—' : `${frame.qMin}%`;
        this.pendingAsk = frame.ask ?? null;
        if (frame.collab) {
          this.playMorseWaveform('paper-plane-collab');
        } else if ((this.pendingAsk && this.pendingAsk.rk >= 2) || (frame.qMin !== 255 && frame.qMin <= 15)) {
          this.playMorseWaveform('high-risk-or-low-quota');
        } else if (this.pendingAsk) {
          this.playMorseWaveform('pending-normal-ask');
        } else {
          this.playMorseWaveform('task-completed');
        }
      });
    } catch (err) {
      this.statusMsg = `Wear Engine P2P standby: ${String(err)}`;
    }
  }

  private sendDecision(action: 'allow-once' | 'deny'): void {
    if (!this.pendingAsk) return;
    if (action !== 'deny' && this.pendingAsk.rk >= 2) return;
    const json = buildHarmonyDecision(this.pendingAsk, action);
    try {
      const p2pClient = wearEngine.getP2pClient(getContext(this));
      p2pClient.sendMessage({ content: new TextEncoder().encode(json) });
    } catch {
      // Ignored when detached from phone Wear Engine
    }
    this.playMorseWaveform('task-completed');
    this.pendingAsk = null;
  }

  build() {
    Column() {
      Text('MAGPIE DECK · 鹊枢')
        .fontColor('#34D399')
        .fontSize(15)
        .fontWeight(FontWeight.Bold)
      Row() {
        Text(`Busy ${this.busy}`).fontColor('#F4F4F7').fontSize(13)
        Text(` · Quota ${this.qMinLabel}`).fontColor('#9EA3B0').fontSize(13)
      }.margin({ top: 6 })

      if (this.pendingAsk) {
        Column() {
          Text(`${this.pendingAsk.nd} · ${this.pendingAsk.ag}`)
            .fontColor('#34D399')
            .fontSize(12)
          Text(this.pendingAsk.sm)
            .fontColor('#FFFFFF')
            .fontSize(14)
            .maxLines(3)
            .margin({ top: 4 })
          if (this.pendingAsk.rk >= 2) {
            Text('高危拦截 · 请回手机端/PC确认')
              .fontColor('#F87171')
              .fontSize(12)
              .margin({ top: 6 })
          } else {
            Button(`批准 #${this.pendingAsk.ft}`)
              .width('92%')
              .height(42)
              .backgroundColor('#059669')
              .margin({ top: 8 })
              .onClick(() => this.sendDecision('allow-once'))
          }
          Button('拒绝')
            .width('92%')
            .height(42)
            .backgroundColor('#DC2626')
            .margin({ top: 6 })
            .onClick(() => this.sendDecision('deny'))
        }
        .padding(10)
        .backgroundColor('#141518')
        .borderRadius(14)
        .margin({ top: 10 })
      } else {
        Text(this.statusMsg).fontColor('#9EA3B0').fontSize(13).margin({ top: 24 })
      }
    }
    .width('100%')
    .height('100%')
    .backgroundColor('#000000')
    .padding(12)
    .justifyContent(FlexAlign.Start)
  }
}

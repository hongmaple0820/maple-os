// ArkTS HarmonyOS Wearable Entry Page (Magpie Deck)
@Entry
@Component
struct Index {
  @State busyCount: number = 0;
  @State quotaMin: string = '--%';
  @State askSummary: string = 'All agents idle';
  @State canApproveOnWrist: boolean = false;
  @State circuitBroken: boolean = false;

  build() {
    Column() {
      Text('鹊枢 · Magpie Deck')
        .fontSize(16)
        .fontWeight(FontWeight.Bold)
        .fontColor('#F8FAFC')
      Text(`${this.busyCount} busy · ${this.quotaMin}`)
        .fontSize(13)
        .fontColor('#38BDF8')
        .margin({ top: 4 })
      Text(this.askSummary)
        .fontSize(14)
        .fontColor('#E2E8F0')
        .margin({ top: 10 })
      if (this.circuitBroken) {
        Text('High risk — verify on phone')
          .fontSize(12)
          .fontColor('#FB7185')
          .margin({ top: 6 })
      }
      Row() {
        if (this.canApproveOnWrist) {
          Button('Allow').backgroundColor('#10B981').height(38)
        }
        Button('Deny').backgroundColor('#EF4444').height(38)
      }.margin({ top: 12 })
    }
    .width('100%')
    .height('100%')
    .backgroundColor('#000000')
    .padding(16)
  }
}

<!-- SPDX-License-Identifier: GPL-3.0-only -->
# 可变符号与改名表

在仓库根目录运行 `cargo run --release --locked -p miuix-desktop -- --page=1` 打开图标页。搜索 `font`，先看到 `Font`，再看到 `FontSizeWeight`。点击搜索结果定位到网格，点击图标预览字重，右键点击图标复制名称。示例按符号名搜索，文档站点的别名只用于文档搜索。

## 在 egui 中使用

[`Symbol::ALL`](../src/symbols.rs) 按名称列出[全部 920 个符号](../src/symbols/outlines.rs)。用 `name()`、`category()` 和 `default_color()` 读取名称、分类和可选的原生颜色。已知名称时直接用 `Symbol::Font`。下面的程序只依赖 [miuix](../README.md#组件库)，离屏绘制一帧。

```rust
use miuix::{Icon, IconButton, Palette, Symbol, egui, symbols::SymbolWeights};

fn main() {
    let symbol = Symbol::ALL
        .iter()
        .copied()
        .find(|s| s.name().eq_ignore_ascii_case("font"))
        .expect("Font");
    let ctx = egui::Context::default();
    let _ = ctx.run(Default::default(), |ctx| {
        Palette::LIGHT.apply(ctx);
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add(
                Icon::new(symbol)
                    .size(28.0)
                    .weight(SymbolWeights::MEDIUM)
                    .content_description(symbol.name()),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add(IconButton::symbol(Symbol::Back, "Back"));
            });
        });
    });
}
```

[`Icon::new`](../src/icon.rs) 默认继承内容色，按常规字重的宽高比布局。`symbol.widget()` 默认使用 24 点方框和原生颜色，没有原生颜色时用黑色。两者都支持连续字重 150–700，默认 `REGULAR` 为 330，示例的 `MEDIUM` 为 430。预览中的五个快捷值为 250、305、330、430、500，滑块可选到两端。

从右向左阅读时，`IconButton::symbol` 和 `GlassIconButton::new` 会[镜像返回符号](../src/symbols.rs) `Back` 与 `ChevronBackward`。直接使用 `Icon`、`symbol.widget()` 或 `symbol.paint_weighted(...)` 保留目录中的朝向。

## 从自绘轮廓创建可变图标

在仓库根目录运行 `cargo run --locked --example variable_symbol`。[完整示例](../examples/variable_symbol.rs) 只依赖 `miuix` 及其导出的 `egui`，无需窗口或 GPU。程序将常规字重的 SVG 输出到标准输出，并在标准错误流打印两次离屏绘制的覆盖率。

示例的三角形位于 8 × 8 设计框中。轮廓坐标向上为正，三个顶点是 (4, 7)、(6, 1)、(2, 1)。转为向下为正的 SVG 后，路径为 `M4 1L6 7L2 7Z`。最细和最粗字重把底边分别变为 2 和 6，高度始终为 6。程序从实际提交的网格找到对应的纹理，检查遮罩的平均不透明度是否接近 6/64 和 18/64。

调用 [`VariableSymbol::from_encoded_with_metrics`](../src/symbols/variable.rs) 时，传入上游 `encodedData` 格式的 Base91 字符串和 `SymbolMetrics`。编码包含轮廓点、曲线标记和两端字重的坐标变化量。使用默认度量时可调用 `VariableSymbol::from_encoded`。构造失败返回 `SymbolError`。自定义符号由应用保存，不会加入 `Symbol::ALL`。

示例沿用默认字重轴。轮廓点坐标和前进宽度都按 150–330、330–700 两段线性插值。例如字重 515 位于后一段的中点，三角形底边长为 5。超出范围的字重取最近端点，`NaN` 取默认字重。

自定义字重轴须满足 `0 ≤ min_weight ≤ default_weight ≤ max_weight`，三者均须有限。轮廓不能为空，单点轮廓不绘制，总点数不超过 32,767。基础坐标和两端增量须能用 `i16` 表示。默认字重及两端的前进宽度和设计框高度均须为正。轮廓点（含控制点）向任一侧伸出设计框的距离不能超过一个 em，即 `ascent - descent`。

初始化时解码一次，绘制时用 `Icon::from_variable(&peak).weight(430.)` 借用符号。默认继承内容色，追加 `.tint(None)` 可以使用 `peak.default_color`。需要跨帧保留画笔时，用 `VariableSymbolPainter::from_variable(&peak)`。

## 导出 SVG 与跨帧复用画笔

下面把搜索图标的 SVG 写到标准输出，再用同一支画笔离屏绘制两帧。导出本身无需 egui 上下文。

```rust
use miuix::{Symbol, egui, symbols::painter::VariableSymbolPainter};
use std::cell::Cell;

fn main() {
    let image = Symbol::Search
        .to_image_vector(330.25)
        .with_default_size(48.0);
    println!("{}", image.to_svg());

    let weight = Cell::new(image.weight);
    let mut brush = VariableSymbolPainter::new(Symbol::Search);
    brush.set_weight_with(|| weight.get());
    brush.set_tint(egui::Color32::BLUE);
    let ctx = egui::Context::default();
    for value in [330.25, 500.0] {
        weight.set(value);
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.add(brush.icon().tint(None).content_description("Search"));
            });
        });
    }
}
```

[`ImageVector`](../src/symbols/vector.rs) 固定导出时的字重和宽高比。`with_default_size` 设置高度，`to_svg()` 返回单色 SVG 字符串。自行处理 `nodes` 时，保留各轮廓的方向和二次曲线，在同一路径中按非零绕数填充。逐个填充会盖住放大镜的孔。显示名 `Search@330` 省略了小数，缓存时还要区分实际的 `weight`。

[`VariableSymbolPainter`](../src/symbols/painter.rs) 按常规字重计算布局宽度，绘制时才读取字重。回调借用的值须比画笔存活更久。播放动画时，宿主负责更新字重并请求重绘。`icon()` 默认继承内容色，示例用 `tint(None)` 保留画笔的蓝色。`icon().weight(...)` 只覆盖本次绘制。

## B22 新增

[上游 41c8573](https://github.com/compose-miuix-ui/miuix/tree/41c857342915a4e418bf5b10509eb60c661af080/miuix-icons-symbol) 增加 `Font`，原 919 个条目的轮廓记录没有变化。重新导入这批源码得到的二进制与目录均和仓库文件逐字节相同。

## B21 改名

[上游 45e8c6b](https://github.com/compose-miuix-ui/miuix/commit/45e8c6bcea4263327036d525492ff8d17d427ece) 调整了符号名。[Rust 的 `Symbol`](../src/symbols.rs) 和[图标目录](../src/symbols/outlines.rs)在 B21 使用同一套 919 个名字。图形按字重插值。图标页的英文搜索忽略大小写，Rust 枚举名区分大小写。

升级时，先按旧名查表，再一次性替换。连做两次全局替换会让互换的两个名字指向同一图形。以 [B20](https://github.com/L1angYun/miuix-rs/tree/a6af743a5feded9fcb3a436b7480db78167fea50) 为起点，720 个名字和图形保持不变，199 个原图形换了名字，`Recent` 已移除。对照每个保留符号时，已逐段核对轮廓、字重增量、前进宽度、分类和默认颜色。

桌面示例首页首项用 `HomeFill`，末项用 `SettingsFill`。玻璃组件演示中的首页用 `Home`。徽标示例按上游使用新版 `Messages`，旧版实心气泡对应 `MessagesFill`。

## 旧名仍然能编译的 12 项

下表第二列保留旧图形。第三列说明继续使用旧名会画出哪个旧图形。

| B20 名字 | 保留原图形的 B21 名字 | 旧名现在对应的 B20 图形 |
| --- | --- | --- |
| `Battery` | `BatteryFill` | `BatteryLine` |
| `ContactsCircle` | `ContactsCircleFill` | `ContactsBook` |
| `JumpNext` | `JumpPrevious` | `JumpPrevious` |
| `JumpPrevious` | `JumpNext` | `JumpNext` |
| `Messages` | `MessagesFill` | `Reply` |
| `MultiSplitScreen` | `MultiSplitScreenFill` | `IcMultiSplitScreen` |
| `OrientationLock` | `OrientationLockOff` | `OrientationLockOff` |
| `OrientationLockOff` | `OrientationLock` | `OrientationLock` |
| `Power` | `PowerBold` | `Close2` |
| `ScreenRecording` | `ScreenCaptureSquare` | `ScreenshotScreenRecording` |
| `Tasks` | `TasksFill` | `ToDo` |
| `UsbDrive` | `UsbDriveFill` | `UsbDriveBackupRestore` |

## 仅大小写变化的 9 项

| B20 | B21 |
| --- | --- |
| `DualWiFiAcceleration` | `DualWifiAcceleration` |
| `SuperXiaoai` | `SuperXiaoAi` |
| `SuperXiaoaiMuted` | `SuperXiaoAiMuted` |
| `Volte` | `VoLte` |
| `VolteNoService` | `VoLteNoService` |
| `Whatsapp` | `WhatsApp` |
| `WiFiAnomaly` | `WifiAnomaly` |
| `Xiaoai` | `XiaoAi` |
| `XiaoaiMemory` | `XiaoAiMemory` |

## 其余改名的 178 项

| B20 | B21 |
| --- | --- |
| `AccountsSync` | `ContactsFill` |
| `AddSetCircleBottom` | `AddSmall` |
| `Album1` | `SmartAlbum` |
| `Album2` | `Album` |
| `AppSettings` | `SettingsFill` |
| `BatteryLine` | `Battery` |
| `BatteryNew100Charging` | `Battery100Charging` |
| `BatteryNew100Normal` | `Battery100` |
| `BatteryNew10Charging` | `Battery10Charging` |
| `BatteryNew10Normal` | `Battery10` |
| `BatteryNew20Charging` | `Battery20Charging` |
| `BatteryNew20Normal` | `Battery20` |
| `BatteryNew30Charging` | `Battery30Charging` |
| `BatteryNew30Normal` | `Battery30` |
| `BatteryNew40Charging` | `Battery40Charging` |
| `BatteryNew40Normal` | `Battery40` |
| `BatteryNew50Charging` | `Battery50Charging` |
| `BatteryNew50Normal` | `Battery50` |
| `BatteryNew60Charging` | `Battery60Charging` |
| `BatteryNew60Normal` | `Battery60` |
| `BatteryNew70Charging` | `Battery70Charging` |
| `BatteryNew70Normal` | `Battery70` |
| `BatteryNew80Charging` | `Battery80Charging` |
| `BatteryNew80Normal` | `Battery80` |
| `BatteryNew90Charging` | `Battery90Charging` |
| `BatteryNew90Normal` | `Battery90` |
| `BlacklistFill` | `BlocklistFill` |
| `BottomSplitScreen1` | `BottomSplitScreenFill` |
| `BottomSplitScreen2` | `BottomSplitScreen` |
| `Camera1` | `CameraLens` |
| `Camera2` | `CameraFill` |
| `Card12` | `SimCard1` |
| `Card1SelectedPlus` | `SimCard1Plus` |
| `Card22` | `SimCard2` |
| `Card2SelectedPlus` | `SimCard2Plus` |
| `Carrier` | `StoreFill` |
| `CheckmarkWithCircleBottom` | `CheckCircle` |
| `ClippingBoard` | `Clipboard` |
| `Close1` | `Close` |
| `Close2` | `Power` |
| `Close3` | `CloseSquare` |
| `CloseSetCircleBottom` | `CloseSmall` |
| `CloudCloudDrive` | `Cloud` |
| `ContactsBook` | `ContactsCircle` |
| `CreditSelection` | `CheckCircleFill` |
| `DeletedApps` | `DeleteFill` |
| `Desktop` | `Home` |
| `Discount` | `TagsFill` |
| `DislikeSelected` | `DislikeFill` |
| `DisplayBrightness` | `SunFill` |
| `DoNotDisturbModeMoon` | `DoNotDisturb` |
| `Error1` | `ErrorBold` |
| `Error2` | `Error` |
| `EvenNumberLicensePlateRestriction` | `EvenPlateRestriction` |
| `ExpandMore1` | `ExpandMore` |
| `ExpandMore2` | `UnfoldMore` |
| `ExpandSetCircleBottom` | `ExpandSmall` |
| `FaceId` | `SmileFill` |
| `Feedback1` | `FeedbackFill` |
| `Feedback2` | `Feedback` |
| `FifthGenerationFill` | `Network5GFill` |
| `FifthGenerationLine` | `Network5G` |
| `FrequentlyUsed` | `PinFill` |
| `HarassmentBlocking` | `ShieldFill` |
| `HeavyPrecipitationOccurring` | `PrecipitationExtreme` |
| `HomeScreen` | `HomeFill` |
| `IcMultiSplitScreen` | `MultiSplitScreen` |
| `IcReference` | `ReferenceArrow` |
| `IcSmallWindow` | `SmallWindowPortrait` |
| `IcSmallWindowLandscape` | `SmallWindowLandscape` |
| `IcSplitScreenHorizontal` | `SplitScreenHorizontal` |
| `IcSplitScreenVertical` | `SplitScreenVertical` |
| `IcVerticalDomainNavigation` | `Walk` |
| `InsufficientCloudStorageSpace` | `CloudStorageFull` |
| `JumpToRecording` | `VoiceMessage` |
| `LeftSplitScreen1` | `LeftSplitScreenFill` |
| `LeftSplitScreen2` | `LeftSplitScreen` |
| `LikeSelected` | `LikeFill` |
| `LockScreen` | `LockFill` |
| `Log1` | `Log` |
| `Log2` | `LogProfile` |
| `MainPrecipitationOccurring` | `PrecipitationModerate` |
| `Microphone` | `MicFill` |
| `MiddlePrecipitationOccurring` | `PrecipitationHeavy` |
| `MoreContent` | `TextT` |
| `MoreSettings` | `MoreCircleFill` |
| `Music1` | `Music` |
| `Music2` | `MusicNote` |
| `MusicAudio` | `LocationCheck` |
| `MyFeedback` | `AnnotationFill` |
| `NaturalGasSensorCategory` | `NaturalGasSensor` |
| `NewPhoneNewDevice` | `NewDevice` |
| `NextFill` | `SkipNextFill` |
| `NextLine` | `SkipNext` |
| `NextSetCircleBottom` | `NextSmall` |
| `NoCardSelected` | `SimCardUnknown` |
| `NoNetwork1` | `WifiOff` |
| `NoNetwork2` | `BluetoothSignal` |
| `NotificationReminders` | `NotificationsFill` |
| `OddNumberLicensePlateRestriction` | `OddPlateRestriction` |
| `PauseWithCircle` | `PauseCircle` |
| `PauseWithCircleBottom` | `StopCircle` |
| `PhoneIcon` | `PhoneApps` |
| `PresentPersonalMedicalIdCard` | `ShowMedicalIdCard` |
| `PreviousFill` | `SkipPreviousFill` |
| `PreviousLine` | `SkipPrevious` |
| `Printer` | `PrintFill` |
| `Privacy` | `ShowFill` |
| `PrivacyProtectionWatermark` | `Shield` |
| `RecordingFill` | `RecordingTapeFill` |
| `Remove1` | `Export` |
| `Remove2` | `RemoveCircle` |
| `Repair1` | `RepairFill` |
| `Repair2` | `Repair` |
| `Reply` | `Messages` |
| `RightSplitScreen1` | `RightSplitScreenFill` |
| `RightSplitScreen2` | `RightSplitScreen` |
| `RiskComplaint` | `ReportFill` |
| `ScreenCaptureRecording` | `Viewfinder` |
| `ScreenshotScreenRecording` | `ScreenRecording` |
| `Security1` | `SecurityBolt` |
| `Security2` | `SecurityCheck` |
| `SecurityStatus` | `SecurityCheckFill` |
| `SendActivation` | `UpdateFill` |
| `SmallPrecipitationOccurring` | `PrecipitationLight` |
| `SmartLockCategory` | `SmartLock` |
| `SmokeSensorCategory` | `SmokeSensor` |
| `SnowSnowing` | `Snow` |
| `Sort1` | `Sort` |
| `Sort2` | `SwapVertical` |
| `Starred` | `Star` |
| `SubtractSetCircleBottom` | `SubtractSmall` |
| `SunProtectionAdvised` | `Sun` |
| `SystemUpdate` | `ArrowUp` |
| `TakePhoto` | `Camera` |
| `Talkback` | `VoiceMessageFill` |
| `Th1` | `Calendar1` |
| `Th10` | `Calendar10` |
| `Th11` | `Calendar11` |
| `Th12` | `Calendar12` |
| `Th13` | `Calendar13` |
| `Th14` | `Calendar14` |
| `Th15` | `Calendar15` |
| `Th16` | `Calendar16` |
| `Th17` | `Calendar17` |
| `Th18` | `Calendar18` |
| `Th19` | `Calendar19` |
| `Th2` | `Calendar2` |
| `Th20` | `Calendar20` |
| `Th21` | `Calendar21` |
| `Th22` | `Calendar22` |
| `Th23` | `Calendar23` |
| `Th24` | `Calendar24` |
| `Th25` | `Calendar25` |
| `Th26` | `Calendar26` |
| `Th27` | `Calendar27` |
| `Th28` | `Calendar28` |
| `Th29` | `Calendar29` |
| `Th3` | `Calendar3` |
| `Th30` | `Calendar30` |
| `Th31` | `Calendar31` |
| `Th4` | `Calendar4` |
| `Th5` | `Calendar5` |
| `Th6` | `Calendar6` |
| `Th7` | `Calendar7` |
| `Th8` | `Calendar8` |
| `Th9` | `Calendar9` |
| `ToDo` | `Tasks` |
| `Toolbox` | `VoiceToolbox` |
| `TopSplitScreen1` | `TopSplitScreenFill` |
| `TopSplitScreen2` | `TopSplitScreen` |
| `Universal` | `QuillEdit` |
| `Unstar` | `StarFill` |
| `UsageHelp` | `HelpFill` |
| `UsbDriveBackupRestore` | `UsbDrive` |
| `Waiting` | `Clock` |
| `WaterLeakSensorCategory` | `WaterLeakSensor` |
| `WorldClock` | `ClockFill` |

## 本地核对

`Battery40Charging` 和 `Battery50Charging` 的轮廓数据相同，导入时保留两个名字。

在仓库根目录运行以下命令。第一条使用 Node.js 在临时目录测试同图异名、无效输入和替换 `outlines.rs` 失败后恢复 `outlines.bin` 的行为。第二条检查仓库内的 920 个符号在 150、330 和 700 三个字重下都能绘出非透明像素。

```sh
node --test tools/test-import-symbols.mjs
cargo test --locked -p miuix --lib symbols::tests::the_entire_catalog_rasterizes_at_each_master -- --exact
```

两项测试都不读取上游源码。要复核生成结果，请在干净的工作副本中按[导入说明](PORTING.md#复现)用对应版本的本地上游源码重新生成，再运行 `git diff --exit-code HEAD -- src/symbols/outlines.rs src/symbols/outlines.bin`。导入命令会覆盖这两个文件。

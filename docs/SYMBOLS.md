<!-- SPDX-License-Identifier: GPL-3.0-only -->
# 可变符号与改名表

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

## B22 新增

[上游 2cbbe81](https://github.com/compose-miuix-ui/miuix/tree/2cbbe8106ba3213f2bbd5d23015d24f99b8599cb/miuix-icons-symbol) 增加 `Font`，Rust 以 `Symbol::Font` 访问。现有 920 个名称，原 919 个条目的轮廓记录没有变化。重新导入这批源码得到的二进制与目录均和仓库文件逐字节相同。图标示例与上游示例均按符号名检索，文档站点的别名只用于文档搜索。

## 本地核对

[上游 c27bc93](https://github.com/compose-miuix-ui/miuix/tree/c27bc93ba7b25a4d4e8d75529585e10c2276db52/miuix-icons-symbol) 沿用这 919 个名字。`Battery40Charging` 和 `Battery50Charging` 的轮廓数据相同，导入时保留两个名字。

在仓库根目录运行以下命令。第一条使用 Node.js 在临时目录测试同图异名、无效输入和替换 `outlines.rs` 失败后恢复 `outlines.bin` 的行为。第二条检查仓库内的 920 个符号在 150、330 和 700 三个字重下都能绘出非透明像素。

```sh
node --test tools/test-import-symbols.mjs
cargo test --locked -p miuix --lib symbols::tests::the_entire_catalog_rasterizes_at_each_master -- --exact
```

两项测试都不读取上游源码。要复核生成结果，请在干净的工作副本中按[导入说明](PORTING.md#复现)用对应版本的本地上游源码重新生成，再运行 `git diff --exit-code HEAD -- src/symbols/outlines.rs src/symbols/outlines.bin`。导入命令会覆盖这两个文件。

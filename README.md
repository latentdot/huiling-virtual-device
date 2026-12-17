# 回聆虚拟设备 · Huiling Virtual Device

[下载桌面版](https://github.com/latentdot/huiling-virtual-device/releases) · [使用指南](docs/使用指南.md) · [服务端接入](docs/服务端接入.md) · [本机测试示例](docs/ota-lab.md) · [English](README.en.md)

回聆虚拟设备是一款兼容小智 AI 通信协议的开源桌面客户端。在 Mac 或 Windows 上，用电脑的麦克风和扬声器就能体验语音对话，也能测试自己搭建的服务端。

**没有 ESP32 开发板？** 选一个想体验的平台，按提示绑定，就能直接开口提问。换个平台问同一个问题，就能比较音色、连续对话和打断效果。

**正在调试服务端？** 在地址簿里切换 OTA 地址，用新的虚拟 MAC 测首次绑定，再切回原身份测重连。调试台直接显示连接和音频日志，无需连接开发板串口。

![回聆虚拟设备，在电脑上联调小智协议语音服务](docs/assets/cover.png)

## 第一次语音对话

从[预览版下载页](https://github.com/latentdot/huiling-virtual-device/releases/tag/v0.4.0)选择对应系统的 ZIP，完整解压后打开应用。

- **Mac** 需要 Apple 芯片和 macOS 14.2 或更高版本。打开 `Huiling Virtual Device.app`。预览版采用临时签名，未经 Apple 公证。
- **Windows x64** 运行 `hvd-desktop.exe`，保留同目录的文件。当前为未签名的交叉构建，尚待 Windows 实机验证。[运行环境与源码构建](docs/使用指南.md)

1. **选麦克风。** 点「本地试机」，按住蓝色按键说一句，松开听回放。确认听得清，再点「结束试机」。
2. **选平台。** 点「小智 AI」或「回聆平台」，也可以填自己的设备 OTA 地址。点「连接设备」。如果看到绑定码，到对应平台输入，再回来点「已完成绑定，检查结果」。
3. **唤醒后提问。** 看到「待唤醒」，点一下蓝色按键，等「聆听中」再说话。在线对话不用一直按住。想用声音唤醒，可以开启「本地语音唤醒」，念出屏幕上的词。

> 开启语音唤醒后，待机时麦克风在本机检测唤醒词。连接会发送虚拟设备标识，唤醒后语音会传给所选平台，可能消耗额度。点「断开设备」可停止采集。

<p align="center">
  <a href="docs/assets/xiaozhi.png"><img src="docs/assets/xiaozhi.png" width="368" alt="选择「小智 AI」后，连接面板自动填入设备 OTA 地址"></a>
  <a href="docs/assets/listening.png"><img src="docs/assets/listening.png" width="368" alt="设备进入「聆听中」，麦克风输入电平随声音变化"></a>
  <br>
  <sub>选「小智 AI」会自动填入 OTA 地址。进入「聆听中」后，看绿色电平条就知道麦克风有没有收到声音。</sub>
</p>

## 能接哪些小智协议服务端？

[小智 ESP32](https://github.com/78/xiaozhi-esp32) 是运行在开发板上的开源固件。回聆虚拟设备参考它的 [OTA 说明](https://docs.xiaozhi.me/zh/reference/ota.html)和[通信协议](https://github.com/78/xiaozhi-esp32/blob/main/docs/websocket.md)，在电脑上模拟设备端。所选服务端负责识别语音、生成回答并返回音频。

| 服务端 | 连接方式 | 验证范围 |
| --- | --- | --- |
| [小智 AI 官方服务](https://xiaozhi.me/) | 选「小智 AI」 | [0.4.0 Mac 版已实测语音问答](docs/验证记录.md#小智-ai-官方服务) |
| [社区项目 xiaozhi-esp32-server](https://github.com/xinnan-tech/xiaozhi-esp32-server) | 自行部署后，按[项目说明](https://github.com/xinnan-tech/xiaozhi-esp32-server/blob/main/docs/firmware-setting.md)找到设备 OTA | 由社区独立维护，尚未对特定发行版完成联调 |
| [回聆 AIoT 在线演示](https://demo.huilingaiot.com/) | 选「回聆平台」，在演示站控制台绑定 | 早期版本已完成语音问答，0.4.0 未重测线上对话 |

**使用小智或自建服务无需回聆账号。** 回聆演示站仅供企业评估，未面向个人日常运营。演示积分售价相对较高，不建议个人长期充值使用。

还有其他服务端？填写它提供的 **HTTP(S) 设备 OTA 地址**。设备从这里获取绑定信息和语音通道配置。控制台网址、WebSocket 地址和大模型 API 都不能直接填在这里。[查看地址示例和接入限制](docs/服务端接入.md)

## 开发者如何切换 OTA 和虚拟 MAC？

用开发板换服务端，有时要进入配网模式、改地址、重启。参数写在固件里时，还可能需要重新烧录。用虚拟设备做对照测试，可以把开发板留在原来的环境里。

| 要测什么 | 在虚拟设备上怎么做 |
| --- | --- |
| 同一个问题，两个服务端的表现有什么不同？ | 把两个 OTA 地址分别存为「开发环境」和「测试环境」。在第一个环境提问，断开后切到第二个，用同一个麦克风重复提问 |
| 新设备能绑定，老设备还能连吗？ | 断开后点机身左上角 MAC 旁的铅笔，选「随机生成 → 使用此地址」。测完选回历史 MAC，点「使用此地址」后重连 |
| 改完服务端，语音链路还通吗？ | 用命令行工具 `hvd` 重复发送同一段测试音频，比较两次的握手结果、收发帧数和解码结果 |

桌面端按完整 OTA 地址分别保存虚拟 MAC 和客户端 UUID。更换身份可能需要重新绑定。切回原地址时会恢复上次使用的身份。绑定是否有效取决于服务端。更换虚拟 MAC 不会改变电脑网卡地址。

<p align="center">
  <img src="docs/assets/ota-book.png" width="320" alt="地址簿里保存了本机回声和模拟绑定两个 OTA 地址">
  <img src="docs/assets/mac-history.png" width="320" alt="同一服务端可生成新虚拟 MAC，也可从历史记录恢复旧身份">
</p>

**手边没有服务端也能测。** 打开「调试台 → 本机双协议自检」，用测试音检查 WebSocket 和 MQTT + UDP，全程无需账号或麦克风。也可以[在本机启动两个 OTA 服务，分别测试回声与绑定](docs/ota-lab.md)。

## 已绑定却没回复，怎么查日志？

打开「调试台 → 设备日志」，按会话、音频或异常筛选。**换环境前先复制需要的日志**，下次连接会清空上一轮事件。

<p align="center">
  <a href="docs/assets/device-log.png"><img src="docs/assets/device-log.png" width="368" alt="调试台的设备日志显示本机自检中发送和解码的音频帧数"></a>
  <a href="docs/assets/audio.png"><img src="docs/assets/audio.png" width="368" alt="在「对话与音频」中分别回放上行提问和下行回复，查看识别文字"></a>
  <br>
  <sub>设备日志展示本机自检结果。「对话与音频」用一段模拟问答演示上行和下行回放。</sub>
</p>

- **只有 OTA 成功。** 「待唤醒」表示已取得配置。先唤醒，再看 `LINK` 和 `hello` 握手记录，确认语音通道是否建立。
- **已经发送音频。** 查看 `OPUS` 的发送和解码记录。客户端发出音频后，还要对照服务端日志确认收到了多少、识别出了什么。
- **回复只听见开头。** 在「对话与音频」开启记录，复现后断开，分别回放上行和下行。如果下行回复完整，先查 `PLAY`、`BUFFER` 和 `BARGE`，看播放时是否发生了停顿或打断。

对话正文和音频默认不记录。记录前请征得参与者同意，导出的 WAV 和 JSON 请妥善保管。[音频排查指南](docs/使用指南.md#用调试台定位问题)

## 验证与反馈

[0.4.0 验证记录](docs/验证记录.md) · [本机回归脚本](scripts/smoke.mjs) · [反馈兼容性](https://github.com/latentdot/huiling-virtual-device/issues/new?template=compatibility.md) · [贡献指南](CONTRIBUTING.md) · [安全与隐私](SECURITY.md)

欢迎分享跑通的组合和遇到的问题。请注明客户端版本、服务端项目和版本、使用的协议，以及完成了哪些步骤。请勿公开绑定码、设备标识、凭据或录音。拾音距离、外放回声、功耗和硬件认证仍需在实物上验证。

本项目由回聆科技独立开发，与小智官方及社区服务端团队无隶属关系。[MIT 许可](LICENSE)适用于虚拟设备、命令行工具和本机测试服务的自有代码。商业平台单独提供。[引用本项目](CITATION.cff) · [第三方许可](THIRD_PARTY_NOTICES.txt)

## 关于回聆科技

<a href="docs/assets/wecom.png"><img align="right" width="148" src="docs/assets/wecom.png" alt="回聆科技企业微信，点击查看大图"></a>

[回聆科技](https://www.huilingaiot.com/)专注于 AI 交互，为企业提供从软硬件研发到量产交付的一站式解决方案。

**[回聆 AIoT 标准平台](https://www.huilingaiot.com/projects/aiot-standard-platform/)** 覆盖语音与视觉交互、智能体、知识库、工具调用、设备管理和运营计费等行业通用功能。企业可在自己的服务器上独立部署，无需从头搭建后台。

平台支持主流语音识别、大模型和语音合成 API，也支持自部署模型和多家厂商按设备授权的 AI 服务（License）。企业可根据效果和成本按需接入。切换已接入的服务时，设备绑定、智能体配置、知识库和业务记录仍保留在企业自己的平台上，无需迁移数据，用户也不用重新绑定设备。

需要**软硬件定制开发**时，回聆可从硬件设计做起，配套开发固件、客户端和服务端，再完成整机联调、样机验证和批量生产。已有的硬件和自研系统可以继续沿用。标准平台、软硬件开发和生产均可按需选择，不捆绑。

**产品合作** · [企业微信联系回聆科技](https://work.weixin.qq.com/u/vc405e20d3ecc5ae59?v=5.0.9.224799&bb=346cdb084d) 或用微信扫码。项目使用问题请提交 [Issue](https://github.com/latentdot/huiling-virtual-device/issues)。

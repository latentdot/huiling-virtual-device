# Huiling Virtual Device

[Download](https://github.com/latentdot/huiling-virtual-device/releases) · [Local test walkthrough](docs/ota-lab.md#english) · [User guide in Chinese](docs/使用指南.md) · [中文](README.md)

Huiling Virtual Device is an open-source desktop client for the Xiaozhi AI voice protocol. Use your computer’s microphone and speakers to try a voice assistant or test a server you host yourself.

**Trying a voice assistant?** Pick a service, pair the virtual device if prompted, and start talking. Try a follow-up question or interrupt a reply. You can do this without an ESP32 board, a USB cable or a firmware flash.

**Testing multiple servers?** Save several OTA endpoints, switch between them and test first-time pairing with a fresh virtual MAC address. Inspect connection and audio events in the app without attaching a serial console to a board.

![Huiling Virtual Device ready to wake up. The desktop interface is in Chinese. This screenshot uses sample data.](docs/assets/wake.png)

## Start a conversation on macOS or Windows

Extract the entire ZIP from the [0.4.0 preview release](https://github.com/latentdot/huiling-virtual-device/releases/tag/v0.4.0). The interface is in Chinese. The labels below match the buttons in the app.

- **Mac** requires Apple Silicon and macOS 14.2 or later. Open `Huiling Virtual Device.app`. The build is ad hoc signed and has not been notarized by Apple.
- **Windows x64** users should keep the DLL and `wake` folder next to `hvd-desktop.exe`. The app needs WebView2 Runtime. Offline wake detection also needs the x64 Visual C++ runtime. This unsigned cross-build has yet to be tested on Windows hardware.

1. **Check the microphone.** Select an input, click **本地试机** (local test), hold the blue button while speaking and release it to hear the recording. Click **结束试机** to leave the test.
2. **Choose a server.** Select a preset or paste your device OTA URL. Click **连接设备** (connect). If a pairing code appears, enter it on that service’s website, then click **已完成绑定，检查结果** to check the result.
3. **Wake the device.** At **待唤醒** (standby), tap the blue button once. Speak when you see **聆听中** (listening). You can also enable **本地语音唤醒** and say the displayed wake phrase.

> Wake detection keeps the microphone active locally in standby. Connecting sends virtual device identifiers to the selected service. After wake-up, the service receives your speech and may charge for usage. Click **断开设备** to disconnect and stop capture.

<p align="center">
  <a href="docs/assets/xiaozhi.png"><img src="docs/assets/xiaozhi.png" width="368" alt="Selecting 小智 AI fills in the device OTA URL"></a>
  <a href="docs/assets/listening.png"><img src="docs/assets/listening.png" width="368" alt="The green input meter shows microphone activity while the device is listening"></a>
  <br>
  <sub>Selecting 小智 AI fills in the OTA URL. In 聆听中 (listening), the green meter shows microphone input.</sub>
</p>

## Which Xiaozhi servers can I use?

This client simulates the device side of [Xiaozhi ESP32](https://github.com/78/xiaozhi-esp32) using the public [OTA specification](https://docs.xiaozhi.me/zh/reference/ota.html) and [protocol documentation](https://github.com/78/xiaozhi-esp32/blob/main/docs/websocket.md). The server recognizes speech, generates the answer and returns audio. The community server listed below is maintained separately from the official service.

| Service | How to connect | Test status |
| --- | --- | --- |
| [Official Xiaozhi service](https://xiaozhi.me/) | Select **小智 AI** | A user confirmed that voice chat worked in [v0.4.0 on macOS](docs/验证记录.md#小智-ai-官方服务). |
| [xiaozhi-esp32-server](https://github.com/xinnan-tech/xiaozhi-esp32-server) | Use your server’s [device OTA URL](https://github.com/xinnan-tech/xiaozhi-esp32-server/blob/main/docs/firmware-setting.md) after setup. | No community release tested end to end yet. |
| [Huiling AIoT demo](https://demo.huilingaiot.com/) | Select **回聆平台** and pair in the demo console. | Voice chat worked on earlier builds. No live retest on 0.4.0. |

You don’t need a Huiling account to use Xiaozhi or your own server. The Huiling demo is for business evaluation. Credit prices are relatively high, so we don’t recommend it for long-term personal use.

For other compatible servers, enter the **HTTP(S) device OTA URL**. The client fetches pairing instructions and connection settings there. A dashboard URL, a direct WebSocket URL or an LLM API endpoint won’t work in this field.

## Switch servers and repeat a test

Changing servers on a physical board can mean entering setup mode, editing the URL and restarting. Some firmware builds hard-code test settings and require a reflash. With the desktop client you can leave your board configured as it is.

| Test | Steps |
| --- | --- |
| Compare two servers | Save each OTA URL under a name in **地址簿** (address book). Ask the same question with the same microphone, disconnect and switch servers. |
| Test a new device, then reconnect an existing one | Disconnect. Click the pencil beside the MAC, then **随机生成** (generate) and **使用此地址** (apply). After testing, pick the original MAC from the history and apply it again. |
| Repeat a test after a server change | Send the same WAV file with the `hvd` CLI and compare handshake results, frame counts and decoded audio statistics. |

The desktop app keeps a separate history of virtual MAC and client UUID pairs for each full OTA URL. Switching back restores the local identity. The server must still recognize the pairing. Your computer’s network adapter keeps its original MAC address.

<p align="center">
  <img src="docs/assets/ota-book.png" width="320" alt="Saved OTA endpoints for a local echo server and a pairing simulator">
  <img src="docs/assets/mac-history.png" width="320" alt="Two example MAC addresses saved for one server">
</p>

**No server yet?** Choose **调试台 → 本机双协议自检** for a WebSocket and MQTT + UDP loopback check. No account or microphone is required. The [two-endpoint walkthrough](docs/ota-lab.md#english) covers the desktop controls and CLI commands.

## Paired but getting no reply?

Open **调试台 → 设备日志** (device log) and filter by session, audio or warnings. **Copy the events you need before switching servers.** Starting a new connection clears the previous log.

<p align="center">
  <a href="docs/assets/device-log.png"><img src="docs/assets/device-log.png" width="368" alt="The device log shows sent and decoded audio frames during a local loopback test"></a>
  <a href="docs/assets/audio.png"><img src="docs/assets/audio.png" width="368" alt="Separate playback controls for the outgoing question and incoming reply, with a sample transcript"></a>
  <br>
  <sub>The log shows a local loopback test. The replay screen uses a sample conversation.</sub>
</p>

- **OTA succeeded.** Standby means the client has its settings. Wake it, then check `LINK` and the `hello` exchange to see whether the voice channel opened.
- **The client sent audio.** Check `OPUS` for sent and decoded frames. Use server logs to confirm what reached the server and how it was transcribed.
- **Playback stops mid-sentence.** Enable capture in **对话与音频** (conversation and audio), reproduce the issue and disconnect. Replay both directions. If the incoming track is complete, check `PLAY`, `BUFFER` and `BARGE` for playback gaps or interruptions.

Transcript and audio capture are off by default. Get consent before recording and keep exported WAV and JSON files private.

## Testing and contributions

[0.4.0 test notes in Chinese](docs/验证记录.md) · [Loopback tests](scripts/smoke.mjs) · [Report compatibility](https://github.com/latentdot/huiling-virtual-device/issues/new?template=compatibility.md) · [Build from source](docs/使用指南.md#从源码构建) · [Contribute](CONTRIBUTING.md) · [Security](SECURITY.md)

Reports of successful tests are welcome too. Include the client and server versions, transport and last successful step. Omit credentials, pairing codes, device IDs and recordings. Test microphone range, acoustic echo, power consumption and hardware authentication on a physical device.

Huiling Technology developed this client independently of the Xiaozhi firmware and community server teams. The MIT license covers the original code for the virtual device, CLI and local test server. [MIT license](LICENSE) · [Cite this project](CITATION.cff) · [Third-party notices](THIRD_PARTY_NOTICES.txt)

## About Huiling Technology

<a href="docs/assets/wecom.png"><img align="right" width="148" src="docs/assets/wecom.png" alt="Huiling Technology WeCom contact QR code. Click to enlarge."></a>

[Huiling Technology](https://www.huilingaiot.com/) specializes in AI interaction, taking products from hardware and software design through volume production.

**[Huiling AIoT Standard Platform](https://www.huilingaiot.com/projects/aiot-standard-platform/)** brings together voice and vision, AI agents, knowledge bases, tool calling, device management and billing. Teams can deploy it on their own servers and reuse these capabilities across products.

Teams can choose APIs from major speech recognition, language model and speech synthesis providers, run their own models or use per-device licenses from multiple vendors. As costs or performance change, teams can switch between integrated providers. Device bindings, agent settings, knowledge bases and business records stay on the company’s own platform. There’s no data migration, and users don’t need to pair their devices again.

For **custom development and manufacturing**, Huiling can design the hardware, develop the firmware, client apps and backend services, then handle system integration, prototype testing and volume production. Teams can keep their existing hardware and software and choose the platform, development or manufacturing services independently.

[Contact Huiling on WeCom](https://work.weixin.qq.com/u/vc405e20d3ecc5ae59?v=5.0.9.224799&bb=346cdb084d) or scan with WeChat. For client support, [open an issue](https://github.com/latentdot/huiling-virtual-device/issues).

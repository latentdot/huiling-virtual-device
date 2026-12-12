# Huiling Virtual Device

[中文](README.md) · [Preview downloads](https://github.com/latentdot/huiling-virtual-device/releases) · [Test history (Chinese)](docs/验证记录.md)

Test a Xiaozhi-compatible voice server on a computer before your ESP32 board arrives. This independent desktop client simulates device registration, pairing, wake-up and voice conversations. The desktop UI is in Chinese. A command-line client and a local echo server share the same Rust protocol implementation.

![Desktop client waiting for wake-up, simulated configuration](docs/assets/wake.png)

## Run a local check

Download and extract the entire archive. Apple Silicon requires macOS 14.2 or later. The Mac build is ad hoc signed and unnotarized. Windows x64 is an unsigned cross-build pending native device testing. Keep the bundled DLL and wake files together. Windows needs WebView2 Runtime and the x64 Visual C++ runtime for offline wake detection.

Open **调试台 → 本机双协议自检**. This loopback check transfers 20 audio frames over each transport without a microphone or platform account. For a CLI check, run `./hvd lab --port 19520` in one terminal, then run these commands in another. In Windows PowerShell use `.\hvd.exe`.

```sh
./hvd probe --profile loop --ota http://127.0.0.1:19520/ --json
./hvd test --profile loop --transport ws --sample tone --json
./hvd test --profile loop --transport mqtt --sample tone --json
```

## Connect a server

Enter its HTTP(S) device OTA endpoint. Complete pairing on the corresponding platform if requested. Click the blue key once at **待唤醒** and speak after **聆听中**. Audio goes to the selected service and may incur charges. Local wake detection keeps the microphone active in standby when enabled. Transcript and audio capture for debugging are off by default.

- [Xiaozhi ESP32](https://github.com/78/xiaozhi-esp32) documents the [device protocol](https://github.com/78/xiaozhi-esp32/blob/main/docs/websocket.md). An earlier test reached the official service's OTA and pairing prompt only.
- [xiaozhi-esp32-server](https://github.com/xinnan-tech/xiaozhi-esp32-server) is a separate community backend. Use the OTA endpoint of your deployment. No specific community release has been verified end to end.
- [Huiling AIoT](https://demo.huilingaiot.com/) handled voice conversations in earlier tests. Version 0.4.0 was checked locally over WebSocket and MQTT + UDP. See the [connection guide](docs/服务端接入.md) for limits.

[Huiling's commercial platform](https://www.huilingaiot.com/projects/aiot-standard-platform/) helps hardware teams manage devices, agents, knowledge bases and usage. Teams can deploy privately, switch integrated AI services and commission firmware, hardware or business integration work. The online demo is for enterprise evaluation. Credit prices are relatively high and long-term personal use is discouraged. No Huiling account is required for local tests or other servers.

Original project code is [MIT licensed](LICENSE). The commercial backend is separate. See [third-party notices](THIRD_PARTY_NOTICES.txt) and [build instructions](docs/使用指南.md#从源码构建).

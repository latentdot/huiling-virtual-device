# 不接开发板，怎么测试两个 OTA 地址？

[中文首页](../README.md) · [English](#english)

用预览包里的 `hvd` 同时启动两个本机服务。A 返回测试音频，B 要求先绑定。两个服务都只监听本机，不需要账号，也不会生成 AI 回答。

## 启动两个服务

在解压目录打开两个终端，各运行一条命令。Windows PowerShell 把 `./hvd` 换成 `.\hvd.exe`。看到 `Local echo OTA` 和对应地址后，保持终端打开。

```sh
./hvd lab --port 19520
```

```sh
./hvd lab --port 19521 --activation
```

| 地址簿名称 | 设备 OTA 地址 | 预期结果 |
| --- | --- | --- |
| A · 本机回声 | `http://127.0.0.1:19520/` | 获取配置后进入待唤醒 |
| B · 模拟绑定 | `http://127.0.0.1:19521/` | 首次连接显示模拟绑定码 |

## 切换平台和设备身份

1. 在桌面端打开「地址簿 → 新增地址」，填名称和完整地址，点「保存并选用」。分别保存 A 和 B。保存地址不会发起连接。
2. 选择 A，记下机身左上角的虚拟 MAC。点「连接设备」，看到「待唤醒」后断开。这一步不用开麦。
3. 选择 B 并连接。出现模拟码后，直接断开即可。**请勿向真实平台提交模拟码。**
4. 切回 A，核对原 MAC。点铅笔，选择「随机生成 → 使用此地址」，再从历史记录中选回最初的 MAC，点「使用此地址」。

<p align="center">
  <img src="assets/ota-book.png" width="320" alt="本机测试地址簿">
  <img src="assets/mac-history.png" width="320" alt="同一地址下的两组设备身份">
</p>

**判断结果时注意两点。** 桌面端按完整 OTA 地址保存虚拟 MAC 和客户端 UUID，[身份测试](../apps/desktop/src-tauri/src/library.rs)验证了旧身份恢复。B 的模拟绑定状态属于本次服务进程，所有测试身份共用。要重新看到初始绑定提示，重启 B。真实平台如何区分新老设备取决于它的绑定规则。

## 不开麦，怎么知道音频通了？

在同一目录打开第三个终端，运行[下面的命令](#commands)。前两条检查 A 和 B 的绑定要求，后两条向 A 发送同一段测试音。命令行的身份按 `--profile` 管理，和桌面端分开。`--dir` 将测试配置和最近一次报告放在单独的本地目录，后一次运行会覆盖 `last.json`。

## Commands

```sh
./hvd probe --dir .local/hvd-lab --profile echo --ota http://127.0.0.1:19520/ --json
./hvd probe --dir .local/hvd-lab --profile pair --ota http://127.0.0.1:19521/ --json
./hvd test --dir .local/hvd-lab --profile echo --transport ws --sample tone --json
./hvd test --dir .local/hvd-lab --profile echo --transport mqtt --sample tone --json
```

**0.4.0 发布包在 Apple 芯片 Mac 上的本机结果**，使用临时配置和测试音，未连接外部平台。

| 检查项 / Check | 结果 / Result |
| --- | --- |
| A · `probe` | `binding_required: false` |
| B · `probe` | `binding_required: true` |
| WebSocket · `test` | `tx_frames: 20` · `rx_frames: 20` · `decoded_samples: 19200` |
| MQTT + UDP · `test` | `tx_frames: 20` · `rx_frames: 20` · `decoded_samples: 19200` |

`probe` 成功表示收到配置。是否需要绑定看 `binding_required`。两次 `test` 验证的是本机音频往返，不能据此判断外部平台的识别率、延迟或打断效果。测试结束后，在两个服务终端分别按 Ctrl+C。

## English

[Back to the English README](../README.en.md)

Test two OTA endpoints on one computer without a board, microphone or account. Both servers listen on loopback only. A echoes test audio. B simulates a device that needs pairing. Neither generates AI answers.

1. Open two terminals in the extracted release directory. Run `./hvd lab --port 19520` in the first and `./hvd lab --port 19521 --activation` in the second. In Windows PowerShell use `.\hvd.exe`. Leave both servers running.
2. In the app, use **地址簿 → 新增地址** (address book → add) to save A as `http://127.0.0.1:19520/` and B as `http://127.0.0.1:19521/`. Saving an entry does not connect.
3. Select A, note its virtual MAC, connect and wait for **待唤醒** (standby). Disconnect. Select B and connect. Expect a mock pairing code. Disconnect without entering it anywhere.
4. Switch back to A and verify the original MAC. Click the pencil, generate a new address with **随机生成**, and apply it with **使用此地址**. Select the original MAC in the history and apply it to restore its client UUID as well.
5. In a third terminal, run the [four commands above](#commands). A should return `binding_required: false` and B should return `true`. The table shows results from the 0.4.0 Apple Silicon release. Both transports sent and received 20 frames locally.
6. Stop both servers with Ctrl+C. B shares pairing state across all devices for the lifetime of the process. Restart it to reset pairing. The CLI keeps separate profiles from the desktop app and replaces `last.json` on each run.

These checks exercise configuration, pairing prompts and local audio transport. Use a real server to evaluate recognition, response latency or interruption handling.

[Fixture implementation](../crates/device/src/lab.rs) · [Automated checks](../scripts/smoke.mjs) · [Device identity tests](../apps/desktop/src-tauri/src/library.rs)

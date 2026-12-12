# 安全与隐私

请通过仓库 Security 页的 [Report a vulnerability](https://github.com/latentdot/huiling-virtual-device/security/advisories/new) 私下报告安全问题。如果入口不可用，请通过[回聆官网](https://www.huilingaiot.com/)联系维护者索取私密沟通渠道。请勿在公开 Issue 中提交凭据、个人数据或未修复问题的敏感细节。

只连接受信任的 OTA 服务。它能指定后续音频和控制通道。优先使用加密连接，明文连接只适合受控环境。安装前核对发布页 SHA-256，保持程序和随附动态库完整。

设备身份和地址簿以明文保存在本机。音频和字幕记录默认关闭。主动导出的文件会保留在下载目录，清除内存记录不会删除这些文件。分享前请去掉设备身份、地址、激活信息、密钥、对话和录音。详见[数据存储](docs/使用指南.md#连接设置与数据)。

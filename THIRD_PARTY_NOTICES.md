# 第三方组件与模型声明

本产品包含或按需下载以下第三方组件。发布安装包与模型下载页必须保留本文件及对应许可文本。

## sherpa-onnx

- 项目：https://github.com/k2-fsa/sherpa-onnx
- 用途：本机离线语音识别运行时（SenseVoice）
- 许可：Apache License 2.0
- 分发方式：静态链接进主程序

## ONNX Runtime

- 项目：https://github.com/microsoft/onnxruntime
- 用途：sherpa-onnx 的推理后端
- 许可：MIT License
- 分发方式：随 sherpa-onnx 静态链接

## SenseVoice-Small（int8）

- 来源：https://github.com/FunAudioLLM/SenseVoice
- 转换模型：https://huggingface.co/csukuangfj/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-2024-07-17
- 用途：中文/粤语/英语/日语/韩语离线转写
- 许可：FunASR Model Open Source License Agreement；商用与再分发前须核对上游模型卡，保留模型名称与归属。
- 分发方式：应用内按需下载，不随 DMG 打包，不提交到 Git。
- 本产品不修改模型权重；推理结果由用户自行编辑与确认。

## Whisper / whisper.cpp

- 模型：https://huggingface.co/ggerganov/whisper.cpp
- 运行时：https://github.com/ggerganov/whisper.cpp （通过 whisper-rs）
- 许可：MIT License
- 分发方式：应用内按需下载 GGML 模型；运行时静态链接进主程序。

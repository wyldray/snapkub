# SnapKub

A screen capture app for Windows 11, written in Rust. Capture the screen, draw on the picture, cover private details, and copy Thai and English text out of it, all on your own computer. The app's interface is in Thai.

## Model credits

SnapKub reads text in pictures and finds private details with models that other people made and shared. Thank you to both teams.

| Model | Made by | What it does here | License |
|---|---|---|---|
| [OpenThai2.2-OCR-Text](https://huggingface.co/iapp/OpenThai2.2-OCR-Text-20261127) (`rec.onnx`, `rec2.onnx`) | OpenThai / iApp Technology | Reads Thai and English text | Apache-2.0 |
| [PP-OCRv6-tiny](https://huggingface.co/PaddlePaddle) (`det.onnx`) | PaddlePaddle Authors | Finds where the text is in a picture. iApp also trained its reader from this model | Apache-2.0 |

The model files are exactly as published. Their origin and SHA-256 hashes are in [`models/openthai-ocr-text`](models/openthai-ocr-text/README.md).

## License

SnapKub's own code is under the [MIT License](LICENSE).

Work by other people in this repository keeps its own license:

- Models in `models/openthai-ocr-text`: [Apache-2.0](models/openthai-ocr-text/LICENSE-APACHE-2.0), with their [NOTICE](models/openthai-ocr-text/NOTICE)
- The Prompt typeface by Cadson Demak in `assets/fonts`: [SIL Open Font License 1.1](assets/fonts/OFL.txt)

The full license texts, including those of the Rust libraries, are in the `LICENSES.txt` that comes with the app.

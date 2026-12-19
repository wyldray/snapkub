# OpenThai OCR models

The three ONNX models and the character list that the `ocr` crate reads Thai and English text with.
They are linked into the program with `include_bytes!`, so the app never looks for them on disk.

## Origin

- Repository: <https://huggingface.co/iapp/OpenThai2.2-OCR-Text-20261127>
- Commit: `81237a7e44cee9588ca31bea0f0abdf0653adcb1`
- Maker: iApp Technology, built on PaddlePaddle PP-OCRv6-tiny (see `NOTICE`).
- Licence: Apache-2.0. The licence text is in `LICENSE-APACHE-2.0` and the upstream notice in `NOTICE`.
- The files are exactly as published. Nothing was converted or changed.

## Files

| File | Bytes | SHA-256 |
|---|---|---|
| `det.onnx` | 1,780,590 | `193bab7a04fca699a6c82e6abb5b81bdb28177f0abd4062552b04908dafb19f8` |
| `rec.onnx` | 2,392,837 | `82ec89533346faadcb30df96703dad2dd7521de65709e60d83fd9745b8968124` |
| `rec2.onnx` | 2,392,837 | `6ec0f96f5ade665fc7eb33a9800ed055bc220870cbf963cf97c4750e64cd27ce` |
| `rec_dict.txt` | 1,783 | `259ef2636cec0eeae225ae9fd9a63fa9305285650c22d7ec34fe8a82b24c2f1a` |
| `NOTICE` | 1,117 | `bf146b77496b7893d28a5900dc7286631c767429240b61ba04aa1d495a86168d` |

- `det.onnx` finds lines of text. `rec.onnx` reads a line. `rec2.onnx` is a second reader that is
  only asked about lines where Latin letters are mixed into Thai words.
- `rec_dict.txt` has 528 characters, one per line. The reader's classes are: 0 for "nothing", 1 to 528
  for those lines in order, and 529 for the space.
- Not used and not included: `judge9.onnx`, the dewarping model and the Python runtime of the upstream
  repository.

## Checking the files

After any change, check the files by hand:

```powershell
Get-FileHash -Algorithm SHA256 models\openthai-ocr-text\*
```

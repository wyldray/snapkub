# SnapKub (สแนป-คับ)

แอปแคปหน้าจอสำหรับ Windows 11 เขียนด้วย Rust แคปแล้ววาดกำกับ ปิดข้อมูลลับ และดึงข้อความไทยกับอังกฤษออกจากภาพได้ในเครื่อง

## เครดิตโมเดล

SnapKub อ่านข้อความในภาพและหาข้อมูลลับด้วยโมเดลที่คนอื่นสร้างและเปิดให้ใช้ ขอบคุณทุกทีม

| โมเดล | ผู้สร้าง | ใช้ทำอะไร | License |
|---|---|---|---|
| [OpenThai2.2-OCR-Text](https://huggingface.co/iapp/OpenThai2.2-OCR-Text-20261127) (`rec.onnx`, `rec2.onnx`) | OpenThai / iApp Technology | อ่านข้อความไทยและอังกฤษ | Apache-2.0 |
| [PP-OCRv6-tiny](https://huggingface.co/PaddlePaddle) (`det.onnx`) | PaddlePaddle Authors | หาว่าข้อความอยู่ตรงไหนในภาพ และเป็นฐานที่ iApp เอาไปฝึกต่อเป็นตัวอ่าน | Apache-2.0 |

ไฟล์โมเดลเหมือนต้นฉบับทุกไฟล์ ที่มาและค่า SHA-256 อยู่ใน [`models/openthai-ocr-text`](models/openthai-ocr-text/README.md)

## License

โค้ดของ SnapKub ใช้ [MIT License](LICENSE)

งานของคนอื่นที่อยู่ใน repo นี้ยังใช้ license เดิมของเจ้าของ

- โมเดลใน `models/openthai-ocr-text`: [Apache-2.0](models/openthai-ocr-text/LICENSE-APACHE-2.0) พร้อม [NOTICE](models/openthai-ocr-text/NOTICE)
- ฟอนต์ Prompt ของ Cadson Demak ใน `assets/fonts`: [SIL Open Font License 1.1](assets/fonts/OFL.txt)

license ฉบับเต็มของทุกส่วน รวมทั้งไลบรารี Rust อยู่ใน `LICENSES.txt` ที่ไปกับตัวแอป

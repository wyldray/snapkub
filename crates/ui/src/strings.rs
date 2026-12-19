//! Every word people see, in one place.
//!
//! Rules: a button starts with a verb, one thing has one name everywhere, no technical terms.

pub const APP: &str = "SnapKub";
pub const TRAY_TIP: &str = "SnapKub แคปจอ";

pub mod menu {
    pub const CAPTURE: &str = "แคปจอ";
    pub const LATEST: &str = "เปิดภาพล่าสุด";
    pub const SETTINGS: &str = "ตั้งค่า";
    pub const QUIT: &str = "ปิด SnapKub";
}

pub mod settings {
    pub const TITLE: &str = "ตั้งค่า";
    pub const FIRST_TITLE: &str = "กดปุ่มนี้เพื่อแคปจอ";
    pub const KEY: &str = "ปุ่มแคป";
    pub const KEY_HINT: &str = "คลิกปุ่มข้างบนเพื่อเปลี่ยน";
    pub const KEY_LISTEN: &str = "กดปุ่มที่อยากใช้";
    pub const KEY_CANCEL: &str = "กด Esc เพื่อยกเลิก";
    pub const KEY_TAKEN: &str = "แอปอื่นใช้ปุ่มนี้อยู่ ลองปุ่มอื่น";
    pub const KEY_NEEDS_MORE: &str = "ตัวอักษรต้องกดคู่กับ Ctrl หรือ Alt";
    pub const SNIPPING_TOOL: &str = "Snipping Tool ใช้ปุ่มนี้อยู่";
    pub const OPEN_WINDOWS: &str = "เปิดตั้งค่า Windows";
    pub const AUTOSTART: &str = "เปิดเองเมื่อเปิดเครื่อง";
    pub const TRY: &str = "ลองแคปเลย";
    pub const WHERE: &str = "เปิดหน้านี้ได้อีกจากกรรไกรข้างนาฬิกา";
}

pub mod card {
    pub const COPIED: &str = "คัดลอกแล้ว วางได้เลย";
    pub const COPY_AGAIN: &str = "ยังไม่ได้คัดลอก กดเพื่อคัดลอกอีกครั้ง";
    pub const EDIT: &str = "แก้ไข";
    pub const PIN: &str = "ปัก";
    pub const SAVE: &str = "เซฟ";
    pub const SAVED: &str = "เซฟแล้ว";
    pub const READ: &str = "ดึงข้อความ";
    pub const MORE: &str = "แคปต่อ";
    pub const ALONE: &str = "ไม่เข้าชุด";
    pub const ALONE_TIP: &str = "คัดลอกเฉพาะภาพนี้ ชุดเดิมยังอยู่";

    pub fn number(n: usize) -> String {
        format!("ภาพที่ {n}")
    }

    pub fn set_copied(n: usize) -> String {
        format!("ครบ {n} ภาพ วางทีเดียวได้เลย")
    }
}

pub mod pin {
    pub const SHRINK: &str = "ย่อ";
    pub const GROW: &str = "ขยาย";
    pub const EDIT: &str = "แก้ไข";
    pub const COPY: &str = "คัดลอก";
    pub const COPIED: &str = "คัดลอกแล้ว";
    pub const UNPIN: &str = "เลิกปัก";
}

pub mod set {
    pub const TITLE: &str = "ชุดภาพ";
    pub const SHRINK: &str = "ย่อ";
    pub const END: &str = "จบชุดนี้";
    pub const MORE: &str = "แคปต่อ";
    pub const SEE_ALL: &str = "ดูทั้งชุด";
    pub const READY: &str = "วางทีเดียวได้เลย";
    pub const READY_ONE: &str = "วางได้เลย";
    pub const COPIED_ONE: &str = "คัดลอกแล้ว วางได้เลย";
    pub const AGAIN: &str = "คัดลอกอีกครั้ง";
    pub const REMOVE: &str = "เอาออก";
    pub const BRING_BACK: &str = "เอากลับมา";
    pub const ORDER: &str = "ลากเพื่อสลับลำดับ";
    pub const EMPTY: &str = "ชุดนี้ยังไม่มีภาพ";
    pub const EMPTY_HINT: &str = "กด \"แคปต่อ\" เพื่อเพิ่มภาพแรก";
    pub const STEPS: &str = "ใส่เลขขั้นตอน";
    pub const JOINED: &str = "ต่อเป็นภาพเดียว";
    pub const JOINED_FOR: &str = "สำหรับแอปที่วางได้ทีละภาพ";

    pub fn count(n: usize) -> String {
        format!("{n} ภาพ")
    }

    pub fn copied(n: usize) -> String {
        format!("คัดลอกแล้ว {n} ภาพ วางทีเดียวได้เลย")
    }

    pub fn joined(n: usize) -> String {
        format!("ต่อ {n} ภาพเป็นภาพเดียวแล้ว วางได้เลย")
    }

    pub fn copy_again(n: usize) -> String {
        format!("คัดลอก {n} ภาพอีกครั้ง")
    }

    pub fn taken_out(step: usize) -> String {
        format!("เอาภาพที่ {step} ออกแล้ว")
    }

    /// The line before each picture in a document.
    pub fn heading(step: usize) -> String {
        format!("ขั้นที่ {step}")
    }
}

pub mod notice {
    pub const CAPTURE_FAILED: &str = "แคปจอไม่ได้ ลองกดอีกครั้ง";
    pub const SET_FULL: &str = "ชุดนี้ครบ 30 ภาพแล้ว ภาพนี้คัดลอกแยกให้ จบชุดนี้แล้วเริ่มชุดใหม่ได้เลย";
    pub const NOT_KEPT: &str = "เก็บภาพนี้เข้าชุดไม่ได้ จึงคัดลอกแยกให้ ดูว่าที่ว่างในเครื่องเหลือพอไหม";
    pub const SAVE_FAILED: &str = "เปิดหน้าเซฟไม่ได้ ลองกดเซฟอีกครั้ง";
    pub const PLACE_FAILED: &str = "เซฟไว้ที่นี่ไม่ได้ ลองเลือกที่อื่น";

    pub const COPY_FAILED: &str = "คัดลอกไม่ได้ เพราะแอปอื่นใช้คลิปบอร์ดอยู่ ลองกดอีกครั้ง";
    pub const TOO_MANY_PINS: &str = "ปักครบ 20 ภาพแล้ว เลิกปักบางภาพก่อน";
    pub const PIN_FAILED: &str = "ปักภาพไม่ได้ ลองอีกครั้ง";

    pub fn left_out(steps: &[usize]) -> String {
        let steps: Vec<_> = steps.iter().map(usize::to_string).collect();
        format!("วางภาพที่ {} ไม่ได้ ลองเอาออกจากชุดแล้วแคปใหม่", steps.join(", "))
    }
    pub const CANNOT_START: &str = "เปิด SnapKub ไม่ได้ ลองเปิดเครื่องใหม่แล้วเปิดแอปอีกครั้ง";
}

pub mod overlay {
    pub const DRAG: &str = "ลากเลือก";
    pub const CLICK: &str = "คลิกเอาทั้งหน้าต่าง";
    pub const ENTER: &str = "Enter";
    pub const WHOLE: &str = "ทั้งจอ";
    pub const ESC: &str = "Esc";
    pub const CANCEL: &str = "ยกเลิก";
    pub const SNIPPED: &str = "ฉับ";
}

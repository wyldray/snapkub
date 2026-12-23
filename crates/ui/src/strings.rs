//! Every word people see, in one place.
//!
//! Rules: a button starts with a verb, one thing has one name everywhere, no technical terms.

pub const APP: &str = "SnapKub";
pub const TRAY_TIP: &str = "SnapKub แคปจอ";

/// How keys are called, for people who hear which key does the same as a button.
pub mod keys {
    pub const COPY: &str = "Ctrl+C";
    pub const SAVE: &str = "Ctrl+S";
    pub const UNDO: &str = "Ctrl+Z";
    pub const ENTER: &str = "Enter";
    pub const ESC: &str = "Esc";
    pub const PLUS: &str = "+";
    pub const MINUS: &str = "-";
}

pub mod menu {
    pub const CAPTURE: &str = "แคปจอ";
    pub const LONG: &str = "แคปแบบเลื่อน";
    pub const VIDEO: &str = "อัดวิดีโอ";
    pub const WEB: &str = "ลองเว็บหลายขนาด";
    pub const STOP_VIDEO: &str = "หยุดอัดวิดีโอ";
    pub const LATEST: &str = "เปิดภาพล่าสุด";
    pub const SETTINGS: &str = "ตั้งค่า";
    pub const QUIT: &str = "ปิด SnapKub";

    pub fn later(seconds: u8) -> String {
        format!("แคปในอีก {seconds} วินาที")
    }
}

/// The question before the app ends while pictures are pinned.
pub mod farewell {
    pub const TITLE: &str = "ปิด SnapKub";
    pub const QUIT: &str = "ปิดเลย";
    pub const STAY: &str = "ยังไม่ปิด";

    pub fn question(pins: usize) -> String {
        format!("ถ้าปิดตอนนี้ ภาพที่ปักไว้ {pins} ภาพจะหาย")
    }
}

pub mod settings {
    pub const TITLE: &str = "ตั้งค่า";
    pub const FIRST_TITLE: &str = "กดปุ่มนี้เพื่อแคปจอ";
    pub const KEY: &str = "ปุ่มแคป";
    pub const KEY_HINT: &str = "คลิกปุ่มข้างบนเพื่อเปลี่ยน";
    pub const KEY_LISTEN: &str = "กดปุ่มที่อยากใช้";
    pub const KEY_CANCEL: &str = "กด Esc เพื่อยกเลิก";
    pub const KEY_TAKEN: &str = "แอปอื่นใช้ปุ่มนี้อยู่ ลองปุ่มอื่น";
    pub const KEY_NEEDS_MORE: &str = "ปุ่มนี้ต้องกดคู่กับ Ctrl หรือ Alt";
    pub const SNIPPING_TOOL: &str = "Snipping Tool ใช้ปุ่มนี้อยู่";
    pub const TAKE_KEY: &str = "ให้ SnapKub ใช้แทน";
    pub const SNIPPING_TOOL_HINT: &str = "Win + Shift + S ยังเปิด Snipping Tool ได้เหมือนเดิม";
    pub const KEY_COMES: &str = "กำลังเปลี่ยนปุ่ม";
    pub const KEY_CAME: &str = "แคปด้วยปุ่มนี้ได้แล้ว";
    pub const SNIPPING_TOOL_GONE: &str = "Snipping Tool ไม่ใช้ปุ่มนี้แล้ว";
    /// Windows let go and the key still did not come. Another program waits for it too, or Windows
    /// is one that looks at its switch only when people sign in.
    pub const KEY_STILL_HELD: &str = "ยังใช้ปุ่มนี้ไม่ได้ ลองเปิดเครื่องใหม่หรือใช้ปุ่มอื่น";
    pub const AUTOSTART: &str = "เปิดเองเมื่อเปิดเครื่อง";
    pub const AUTOSTART_HINT: &str = "ถ้าปิดไว้ ครั้งหน้าต้องเปิด SnapKub เองก่อนแคป";
    pub const CAPTURE: &str = "แคปจอ";
    pub const TRY: &str = "ลองแคปเลย";
    pub const WHERE: &str = "เปิดหน้านี้ได้อีกจากกรรไกรข้างนาฬิกา ถ้าไม่เห็นให้กด ^ ก่อน";
    pub const CLOSE: &str = "ปิด (Esc)";

    /// The button that starts listening, with the key that is used now.
    pub fn change_key(key: &str) -> String {
        format!("เปลี่ยนปุ่มแคป ตอนนี้คือ {key}")
    }

    pub fn key_taken(key: &str) -> String {
        format!("แอปอื่นใช้ {key} อยู่ ลองปุ่มอื่น")
    }

    /// The row below says who has the key and offers to change that.
    pub fn key_not_yet(key: &str) -> String {
        format!("ยังแคปด้วย {key} ไม่ได้")
    }
}

/// The windows that put the app on the computer and take it away.
pub mod setup {
    pub const INSTALL_TITLE: &str = "ติดตั้ง SnapKub";
    pub const UNINSTALL_TITLE: &str = "ถอน SnapKub";
    /// What Windows shows about the app when people point at its icon.
    pub const ABOUT: &str = "แคปหน้าจอ แก้ไข แล้ววางได้ทันที";
    pub const ALREADY_OPEN: &str = "หน้าติดตั้งหรือหน้าถอน SnapKub เปิดอยู่แล้ว";
    pub const CANNOT_SHOW: &str = "เปิดหน้าติดตั้งไม่ได้ ลองปิดแอปที่ไม่ได้ใช้ แล้วเปิดไฟล์นี้อีกครั้ง";

    pub const WHERE: &str = "ติดตั้งให้เฉพาะบัญชีที่ใช้อยู่ ไว้ที่";
    pub const SETTINGS_STAY: &str = "การตั้งค่าเดิมยังอยู่ครบ";
    pub const REPAIRS: &str = "ติดตั้งซ้ำได้ ถ้า SnapKub เปิดไม่ขึ้นหรือไอคอนหาย";
    pub const DESKTOP_ICON: &str = "ไอคอนบน Desktop";
    pub const INSTALL: &str = "ติดตั้ง";
    pub const UPDATE: &str = "อัปเดต";
    pub const AGAIN: &str = "ติดตั้งอีกครั้ง";
    pub const INSTALLING: &str = "กำลังติดตั้ง…";
    pub const INSTALLED: &str = "ติดตั้งเสร็จแล้ว";
    pub const OPEN_FROM_START: &str = "ครั้งต่อไปเปิดได้จากเมนู Start";
    pub const OPEN_FROM_BOTH: &str = "ครั้งต่อไปเปิดได้จากเมนู Start หรือไอคอนบน Desktop";
    pub const OPEN: &str = "เปิด SnapKub";
    pub const CANNOT_OPEN: &str = "แต่เปิดให้ไม่ได้ ลองอีกครั้ง หรือเปิดจากเมนู Start";
    pub const NOT_INSTALLED: &str = "ติดตั้งไม่ได้";
    pub const NO_ROOM: &str = "ดูว่าที่ว่างในเครื่องเหลือพอไหม แล้วลองอีกครั้ง";

    pub const STILL_OPEN: &str = "SnapKub ยังเปิดอยู่";
    /// The app asks about work that is not kept. This goes on by itself after that.
    pub const ANSWER_FIRST: &str =
        "ถ้า SnapKub ถามเรื่องภาพที่จะหาย ตอบก่อน\nพอ SnapKub ปิดแล้ว หน้านี้จะทำต่อให้เอง";
    pub const CLOSE_APP: &str = "ปิด SnapKub";
    pub const IN_USE: &str = "แอปอื่นใช้ไฟล์ของ SnapKub อยู่ ปิดแอปนั้นแล้วลองอีกครั้ง";
    pub const TRY_AGAIN: &str = "ลองอีกครั้ง";

    pub const REMOVES: &str = "ลบ SnapKub ออกจากเครื่องนี้";
    pub const PICTURES_STAY: &str = "ภาพที่เซฟไว้ยังอยู่ครบ";
    pub const FORGET: &str = "ลบการตั้งค่าด้วย";
    pub const UNINSTALL: &str = "ถอนการติดตั้ง";
    pub const REMOVING: &str = "กำลังถอน…";
    pub const REMOVED: &str = "ถอน SnapKub แล้ว";
    pub const COME_BACK: &str = "ถ้าอยากใช้อีก เปิดไฟล์ติดตั้งได้ทุกเมื่อ";
    pub const FINISHED: &str = "เสร็จ";
    pub const NOT_REMOVED: &str = "ถอนไม่ได้";
    pub const RESTART_FIRST: &str = "ลองอีกครั้ง ถ้ายังไม่ได้ ให้ปิดแล้วเปิดเครื่องใหม่ก่อน";
    pub const LEFT_OVER: &str = "ถอนแล้ว แต่ยังมีไฟล์เหลืออยู่";
    pub const REMOVE_FOLDER: &str = "ลบโฟลเดอร์นี้เองได้เลย";

    pub fn version(version: &str) -> String {
        format!("เวอร์ชัน {version}")
    }

    pub fn update(was: &str, now: &str) -> String {
        format!("อัปเดตจาก {was} เป็น {now}")
    }

    pub fn is_there(version: &str) -> String {
        format!("เครื่องนี้มีเวอร์ชัน {version} อยู่แล้ว")
    }

    pub fn is_newer(there: &str) -> String {
        format!("เครื่องนี้มีเวอร์ชันใหม่กว่า คือ {there}")
    }

    pub fn goes_back(version: &str) -> String {
        format!("ถ้าติดตั้งต่อ จะกลับไปเป็นเวอร์ชัน {version}")
    }

    pub fn instead(version: &str) -> String {
        format!("ใช้เวอร์ชัน {version} แทน")
    }
}

pub mod card {
    pub const TITLE: &str = "ภาพที่แคป";
    pub const COPIED: &str = "คัดลอกแล้ว วางได้เลย";
    pub const COPY_AGAIN: &str = "ยังไม่ได้คัดลอก กดเพื่อคัดลอก";
    pub const EDIT: &str = "แก้ไข";
    /// What the picture itself does.
    pub const PICTURE: &str = "คลิกภาพเพื่อแก้ไข";
    pub const PIN: &str = "ปัก";
    pub const SAVE: &str = "เซฟ";
    pub const SAVED: &str = "เซฟแล้ว";
    pub const READ: &str = "ดึงข้อความ";
    pub const MORE: &str = "แคปต่อ";
    pub const MORE_TIP: &str = "แคปเพิ่มเป็นชุด แล้ววางทุกภาพทีเดียว";
    pub const ALONE: &str = "ไม่เข้าชุด";
    pub const ALONE_TIP: &str = "คัดลอกเฉพาะภาพนี้ ชุดเดิมยังอยู่";

    pub fn number(n: usize) -> String {
        format!("ภาพที่ {n}")
    }

    /// On the top of a picture that was taken while it was scrolled.
    pub fn long(screens: i32) -> String {
        format!("ยาว {screens} หน้าจอ")
    }

    pub fn set_copied(n: usize) -> String {
        format!("ครบ {n} ภาพ วางทีเดียวได้เลย")
    }
}

pub mod pin {
    pub const TITLE: &str = "ภาพปัก";
    pub const STRIP_TITLE: &str = "ปุ่มของภาพปัก";
    pub const SHRINK: &str = "ย่อ";
    pub const GROW: &str = "ขยาย";
    pub const EDIT: &str = "แก้ไข";
    pub const COPY: &str = "คัดลอก";
    pub const COPIED: &str = "คัดลอกแล้ว";
    pub const UNPIN: &str = "เลิกปัก";
}

pub mod set {
    use domain::web::Device;

    pub const TITLE: &str = "ชุดภาพ";
    pub const SHRINK: &str = "ย่อเป็นแถบ";
    pub const END: &str = "จบชุดนี้";
    pub const MORE: &str = "แคปต่อ";
    pub const SEE_ALL: &str = "ดูทั้งชุด";
    pub const READY: &str = "วางทีเดียวได้เลย";
    pub const READY_ONE: &str = "วางได้เลย";
    pub const COPIED_ONE: &str = "คัดลอกแล้ว วางได้เลย";
    pub const AGAIN: &str = "คัดลอกอีกครั้ง";
    pub const REMOVE: &str = "เอาออก";
    pub const BRING_BACK: &str = "เอากลับมา";
    pub const ORDER: &str = "คลิกเพื่อแก้ไข ลากเพื่อสลับลำดับ";
    pub const EMPTY: &str = "ชุดนี้ยังไม่มีภาพ";
    pub const EMPTY_HINT: &str = "กด \"แคปต่อ\" เพื่อเพิ่มภาพแรก";
    pub const STEPS: &str = "ใส่เลขขั้นตอน";
    pub const JOINED: &str = "ต่อเป็นภาพเดียว";
    pub const JOINED_FOR: &str = "สำหรับแอปที่วางได้ทีละภาพ";
    pub const PICTURE_HINT: &str = "กด Enter เพื่อแก้ไข กด Delete เพื่อเอาออก กด Alt กับลูกศรเพื่อสลับลำดับ";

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

    /// The button on the picture at this step.
    pub fn take_out(step: usize) -> String {
        format!("เอาภาพที่ {step} ออก")
    }

    /// The line before each picture in a document. One of a web page says on which device that is.
    pub fn heading(step: Option<usize>, device: Option<Device>) -> String {
        let step = step.map(|step| format!("ขั้นที่ {step}"));
        let device = device.map(super::web::heading);
        let parts: Vec<_> = step.into_iter().chain(device).collect();
        parts.join(" ")
    }
}

pub mod editor {
    pub const TITLE: &str = "แก้ไขภาพ";
    pub const UNDO: &str = "เลิกทำ (Ctrl+Z)";
    pub const REDO: &str = "ทำซ้ำ (Ctrl+Y)";
    /// After a step back, and after one forward.
    pub const STEPPED: [&str; 2] = ["เลิกทำแล้ว", "ทำซ้ำแล้ว"];
    pub const DELETE: &str = "ลบ (Delete)";
    pub const READ: &str = "ดึงข้อความ";
    pub const PIN: &str = "ปักไว้บนจอ";
    pub const PINNED: &str = "ปักแล้ว";
    pub const PLACED: &str = "ใส่รูปแล้ว";
    pub const SAVE: &str = "เซฟ";
    pub const SAVE_TIP: &str = "เซฟ (Ctrl+S)";
    pub const SAVED: &str = "เซฟแล้ว";
    pub const COPY: &str = "คัดลอก";
    pub const COPY_TIP: &str = "คัดลอก (Ctrl+C)";
    pub const COPY_ENTER: &str = "กด Enter เพื่อคัดลอกแล้วปิด";
    pub const COPY_ENTER_TIP: &str = "คัดลอก (Ctrl+C) กด Enter เพื่อคัดลอกแล้วปิด";
    pub const COPIED: &str = "คัดลอกแล้ว";
    pub const DONE: &str = "เสร็จ";
    pub const WOULD_BE_LOST: &str = "มีภาพที่แก้ไว้แต่ยังไม่ได้คัดลอกหรือเซฟ";
    pub const DONE_SET: &str = "เก็บเข้าชุด";
    pub const DONE_PIN: &str = "เก็บลงภาพปัก";
    pub const CLOSE: &str = "ปิด (Esc)";
    pub const MINIMISE: &str = "ย่อลงแถบงาน";
    pub const FILL_SCREEN: &str = "ขยายเต็มจอ (F11)";
    pub const USUAL_SIZE: &str = "คืนขนาดเดิม (F11)";
    /// Why the button for filling the screen does nothing.
    pub const FILLS_ALREADY: &str = "ภาพใหญ่เต็มจออยู่แล้ว";

    /// Name with its key, what to do with it, and what else can be done once it was used.
    pub const PEN: [&str; 3] = ["ปากกา (P)", "ลากเพื่อวาด", "คลิกเส้นเดิมเพื่อย้ายหรือเปลี่ยนสี"];
    pub const HIGHLIGHTER: [&str; 3] = [
        "ไฮไลต์ (H)",
        "ลากคลุมส่วนที่อยากเน้น",
        "คลิกกล่องเดิมเพื่อย้ายหรือเปลี่ยนสี",
    ];
    pub const ARROW: [&str; 3] = ["ลูกศร (A)", "ลากไปหาจุดที่อยากชี้", "คลิกลูกศรเดิมเพื่อย้ายหรือเปลี่ยน"];
    pub const FIGURE: [&str; 3] = [
        "รูปทรง (R)",
        "ลากเพื่อวาด กด Shift ค้างให้เท่ากัน",
        "คลิกรูปทรงเดิมเพื่อย้ายหรือเปลี่ยน",
    ];
    pub const ICON: [&str; 3] = [
        "ไอคอน (E)",
        "คลิกเพื่อวาง ลากเพื่อกำหนดขนาด",
        "คลิกไอคอนเดิมเพื่อย้ายหรือเปลี่ยน",
    ];
    pub const PICTURE: [&str; 3] = [
        "ใส่รูป (I)",
        "เลือกรูปจากเครื่องมาใส่บนภาพนี้",
        "คลิกรูปที่ใส่ไว้เพื่อย้ายหรือปรับขนาด",
    ];
    pub const BROWSE_TITLE: &str = "เลือกรูปที่จะใส่บนภาพ";
    /// What Windows calls the files that can be chosen.
    pub const BROWSE_KINDS: &str = "รูปภาพ";
    /// The first picture, and more of them.
    pub const BROWSE: [&str; 2] = ["เลือกรูปจากเครื่อง", "เลือกรูปอีก"];
    pub const TEXT: [&str; 3] = ["ข้อความ (T)", "คลิกบนภาพแล้วพิมพ์ได้เลย", "คลิกข้อความเดิมเพื่อแก้"];
    pub const STEP: [&str; 3] = [
        "ตัวเลข (N)",
        "คลิกทีละจุด เลขเรียงต่อให้เอง",
        "คลิกตัวเลขเดิมเพื่อย้ายหรือเปลี่ยน",
    ];
    pub const COVER: [&str; 3] = [
        "ปิดข้อมูลลับ (B)",
        "ลากทับส่วนที่ไม่อยากให้ใครเห็น",
        "คลิกส่วนที่ปิดไว้เพื่อย้ายหรือลบ",
    ];
    /// Finds what is private and covers it.
    pub const FIND: &str = "หาและปิดให้";
    pub const FIND_TIP: &str = "หาเบอร์โทร อีเมล เลขบัตร และเลขบัญชี";
    pub const FINDING: &str = "กำลังหา กดเพื่อหยุด";
    pub const CROP: [&str; 3] = [
        "ครอป (C)",
        "ลากคลุมส่วนที่อยากเก็บไว้",
        "ครอปแล้ว ถ้าเปลี่ยนใจ กดเลิกทำ",
    ];
    pub const BACKDROP: [&str; 3] = ["พื้นหลัง (G)", "กดซ้ำเพื่อเอาออก", "กดซ้ำเพื่อเอาออก"];
    /// Until people have scrolled a long picture once.
    pub const SCROLL_TIP: &str = "หมุนล้อเมาส์เพื่อดูส่วนอื่นของภาพ";
    /// Instead of what to do, while a mark that is there already is picked.
    pub const PICKED: &str = "ลากเพื่อย้าย กด Delete เพื่อลบ";
    pub const PICKED_BOX: &str = "ลากเพื่อย้าย ลากมุมเพื่อปรับขนาด";
    pub const PICKED_TEXT: &str = "คลิกเพื่อแก้ ลากเพื่อย้าย";
    pub const PICKED_ARROW: &str = "ลากเพื่อย้าย ลากปลายเพื่อหมุน";
    /// For arrows with a point in the middle that bends them.
    pub const PICKED_BEND: &str = "ลากเพื่อย้าย ลากจุดกลางเพื่อดัดเส้น";
    pub const PICKED_TIP: &str = "ลากเพื่อย้าย ลากปลายแหลมเพื่อหมุน";
    /// Instead of what `STEP` says, for numbers with a tip.
    pub const STEP_TIP: &str = "คลิกจุดที่อยากชี้ ลากเพื่อหมุนไปทางอื่น";
    pub const WRITING: &str = "กด Enter เมื่อพิมพ์เสร็จ กด Esc เพื่อยกเลิก";
    pub const TYPE_HERE: &str = "พิมพ์แล้วกด Enter";

    /// In the order of `Swatch::ALL`.
    pub const COLOURS: [&str; 6] = ["สีส้ม", "สีขาว", "สีเหลือง", "สีเขียว", "สีน้ำเงิน", "สีดำ"];

    /// In the order of `Badge::ALL`.
    pub const BADGES: [&str; 8] = [
        "หยดน้ำ",
        "หมุดแผนที่",
        "วงกลมปลายแหลม",
        "กล่องคำพูด",
        "ป้ายชี้ทาง",
        "วงกลม",
        "วงแหวน",
        "สี่เหลี่ยม",
    ];

    /// In the order of `Figure::ALL`.
    pub const FIGURES: [&str; 8] = [
        "สี่เหลี่ยม",
        "สี่เหลี่ยมมุมมน",
        "วงกลมหรือวงรี",
        "สามเหลี่ยม",
        "ข้าวหลามตัด",
        "ห้าเหลี่ยม",
        "หกเหลี่ยม",
        "ดาว",
    ];
    pub const FILLED: &str = "ระบายสีเต็มรูป";

    /// Before the number that the first step gets.
    pub const COUNT_FROM: &str = "เริ่มที่";
    pub const COUNT_STEPS: [&str; 2] = ["เริ่มจากเลขน้อยลง", "เริ่มจากเลขมากขึ้น"];
    pub fn counts_from(number: &str) -> String {
        format!("เริ่มที่เลข {number}")
    }

    pub const LINES_TIP: &str = "ปรับเส้น";
    pub const ARROW_LINES_TIP: &str = "ปรับเส้นและหัวลูกศร";
    /// One step thinner, and one step thicker.
    pub const WIDTH_STEPS: [&str; 2] = ["บางลง", "หนาขึ้น"];
    pub fn width(units: u8) -> String {
        format!("ความหนา {units}")
    }
    /// In the order of `LineStyle::ALL`.
    pub const STYLES: [&str; 8] = [
        "เส้นทึบ",
        "เส้นประ",
        "เส้นประยาว",
        "เส้นจุด",
        "เส้นประสลับจุด",
        "เส้นประสลับสองจุด",
        "เส้นคู่",
        "เส้นคลื่น",
    ];
    /// In the order of `Bend::ALL`.
    pub const BENDS: [&str; 4] = ["แนวตรง", "แนวโค้ง", "หักมุมเดียว", "หักสองมุม"];
    /// In the order of `Head::ALL`.
    pub const HEADS: [&str; 8] = [
        "หัวแบบเส้น",
        "หัวทึบ",
        "หัวแหลม",
        "หัวกลวง",
        "ปลายจุด",
        "หัวสองข้าง",
        "ขีดสองข้าง",
        "ไม่มีหัว",
    ];

    pub const ICONS_TIP: &str = "เลือกไอคอน";
    /// In the order of `Icon::all`.
    pub const ICONS: [&str; 35] = [
        "ถูก",
        "ผิด",
        "ระวัง",
        "ข้อมูล",
        "คำถาม",
        "เคล็ดลับ",
        "หัวใจ",
        "ตัวชี้เมาส์",
        "กดตรงนี้",
        "ชอบ",
        "ไม่ชอบ",
        "ดู",
        "ค้นหา",
        "หน้ายิ้ม",
        "ล็อก",
        "กุญแจ",
        "แจ้งเตือน",
        "เวลา",
        "วันที่",
        "ธง",
        "สถานที่",
        "โทรศัพท์",
        "อีเมล",
        "แชต",
        "คน",
        "หน้าแรก",
        "ตั้งค่า",
        "ถังขยะ",
        "ไฟล์",
        "โฟลเดอร์",
        "ลิงก์",
        "ดาวน์โหลด",
        "อัปโหลด",
        "เงินบาท",
        "ตะกร้า",
    ];

    pub const SIZE_STEPS: [&str; 2] = ["ตัวเล็กลง", "ตัวใหญ่ขึ้น"];
    pub fn letters_of(size: &str) -> String {
        format!("ขนาดตัวหนังสือ {size}")
    }
    pub const FONT_TIP: &str = "เปลี่ยนฟอนต์";
    pub const WITH_THAI: &str = "มีตัวอักษรไทย";
    pub const WITHOUT_THAI: &str = "ไม่มีตัวอักษรไทย";
    /// Shows what Thai looks like in a font.
    pub const SAMPLE: &str = "สวัสดี";

    pub fn font(name: &str) -> String {
        format!("ฟอนต์ {name}")
    }

    /// The question before closing, how to lose the work and how to keep it.
    pub const ASK_COPY: [&str; 3] = ["ที่แก้ไว้ยังไม่ได้คัดลอก", "ไม่คัดลอก", "คัดลอกแล้วปิด"];
    pub const ASK_SET: [&str; 3] = ["ที่แก้ไว้ยังไม่ได้เก็บเข้าชุด", "ไม่เก็บ", "เก็บแล้วปิด"];
    pub const ASK_PIN: [&str; 3] = ["ที่แก้ไว้ยังไม่ได้เก็บลงภาพปัก", "ไม่เก็บ", "เก็บแล้วปิด"];
    /// Instead of the question, when all of the app is about to end.
    pub const ASK_ENDS: &str = "ปิด SnapKub แล้วที่แก้ไว้จะหาย";

    pub fn size(w: i32, h: i32) -> String {
        format!("{w} × {h} px")
    }
}

pub mod text {
    pub const TITLE: &str = "ข้อความในภาพ";
    /// What holds the lines.
    pub const LINES: &str = "ข้อความทีละบรรทัด";
    pub const CLOSE: &str = "ปิด (Esc)";
    pub const READING: &str = "กำลังดึงข้อความ";
    pub const COPY_ALL: &str = "คัดลอกทั้งหมด";
    pub const COPY_TIP: &str = "คัดลอกทั้งหมด (Ctrl+C)";
    pub const COPIED: &str = "คัดลอกแล้ว";
    pub const PARTIAL: &str = "ข้อความอาจไม่ครบ ลองเทียบกับภาพดู";
    pub const NOTHING: &str = "ไม่เจอข้อความในภาพนี้";
    pub const NOTHING_HINT: &str = "ลองแคปใหม่ให้ตัวหนังสือใหญ่ขึ้น";
    pub const FAILED: &str = "ดึงข้อความไม่ได้";
    pub const FAILED_HINT: &str = "ลองอีกครั้ง หรือปิดแอปที่ไม่ได้ใช้ก่อน";
    pub const TRY_AGAIN: &str = "ลองอีกครั้ง";

    pub fn ready(lines: usize) -> String {
        format!("ได้ข้อความแล้ว {lines} บรรทัด")
    }
}

/// While something is scrolled and taken as one long picture.
pub mod long {
    pub const TITLE: &str = "แคปแบบเลื่อน";
    pub const ROLLING: &str = "กำลังเลื่อนให้";
    pub const PAUSED: &str = "หยุดรออยู่";
    pub const COME_BACK: &str = "ย้ายเมาส์เข้ามาในกรอบเพื่อไปต่อ";
    pub const BY_HAND: &str = "เลื่อนลงช้า ๆ ได้เลย";
    /// Before anything has been added.
    pub const FOLLOWS: &str = "แอปต่อภาพให้ตามที่เลื่อน";
    pub const END_BY_HAND: &str = "ครบแล้วกดเสร็จ";
    pub const BEHIND: &str = "หาจุดต่อภาพไม่เจอ";
    pub const GO_BACK: &str = "เลื่อนกลับช้า ๆ ไปตรงที่แคปค้างไว้";
    pub const STUCK: &str = "แอปเลื่อนต่อไม่ได้";
    pub const GO_ON: &str = "เลื่อนเองต่อ หรือกดเสร็จ";
    /// Leaves the scrolling to the app, and takes it back.
    pub const ROLL: &str = "ให้แอปเลื่อนจนสุด";
    pub const ROLL_TIP: &str = "แอปเลื่อนลงให้จนสุดหน้าแล้วเก็บภาพเลย";
    pub const TAKE_OVER: &str = "หยุดเลื่อน";
    pub const TAKE_OVER_TIP: &str = "แอปหยุดเลื่อน แล้วคุณเลื่อนต่อเอง";
    pub const DONE: &str = "เสร็จ";
    pub const DONE_TIP: &str = "เอาเท่าที่ได้ตอนนี้ (Enter)";
    pub const CANCEL: &str = "ยกเลิก";
    pub const CANCEL_TIP: &str = "ยกเลิก (Esc)";

    /// The question before what has been taken is thrown away, and its answers.
    pub const ASK: &str = "ทิ้งภาพที่แคปไว้ไหม";
    pub const DISCARD: &str = "ทิ้ง";
    pub const KEEP: &str = "เก็บไว้";

    pub fn so_far(screens: i32) -> String {
        format!("ได้แล้ว {screens} หน้าจอ")
    }
}

/// While people get ready for a capture that is about to start.
pub mod countdown {
    pub const TITLE: &str = "ตั้งเวลาแคป";
    pub const THEN: &str = "แล้วจอจะหยุดให้เลือก";
    pub const CANCEL: &str = "ยกเลิก";

    pub fn waiting(seconds: u8) -> String {
        format!("แคปในอีก {seconds} วินาที")
    }

    pub fn at_once(key: &str) -> String {
        format!("กด {key} แคปเลย")
    }
}

/// The panel next to the part of the screen that is recorded.
pub mod record {
    pub const TITLE: &str = "อัดวิดีโอ";
    pub const COMPUTER_SOUND: &str = "เสียงเครื่อง";
    pub const COMPUTER_SOUND_TIP: &str = "อัดเสียงที่เครื่องกำลังเล่นไปด้วย";
    pub const MICROPHONE: &str = "ไมค์";
    pub const MICROPHONE_TIP: &str = "อัดเสียงพูดจากไมค์ไปด้วย";
    pub const BEGIN: &str = "เริ่มอัด";
    pub const BEGIN_TIP: &str = "นับ 3 วินาทีแล้วเริ่มอัด (Enter)";
    pub const CANCEL: &str = "ยกเลิก";

    /// What will be heard in the video.
    pub const SILENT: &str = "ไม่มีเสียง";
    pub const WITH_COMPUTER: &str = "มีเสียงเครื่อง";
    pub const WITH_MICROPHONE: &str = "มีเสียงจากไมค์";
    pub const WITH_BOTH: &str = "มีเสียงเครื่องและไมค์";

    pub const COUNTING: &str = "กำลังจะเริ่มอัด";
    pub const GET_READY: &str = "เตรียมหน้าจอให้พร้อม";
    pub const STARTING: &str = "กำลังเริ่มอัด";
    pub const ROLLING: &str = "กำลังอัด";
    pub const STOP: &str = "หยุดอัด";
    pub const SAVING: &str = "กำลังเก็บวิดีโอ";
    pub const GIVING_UP: &str = "กำลังยกเลิก";
    pub const WAIT: &str = "รอสักครู่";

    pub const KEPT_AND_COPIED: &str = "อยู่ใน Videos\\SnapKub วางต่อได้เลย";
    pub const KEPT: &str = "อยู่ใน Videos\\SnapKub";
    pub const PLAY: &str = "เปิดดู";
    pub const SHOW_FOLDER: &str = "เปิดโฟลเดอร์";
    pub const DELETE: &str = "ลบ";
    pub const DELETE_TIP: &str = "ย้ายวิดีโอนี้ลงถังขยะ";
    pub const CLOSE: &str = "ปิด";
    pub const CLOSE_TIP: &str = "ปิดแผงนี้ วิดีโอยังอยู่";
    pub const DELETED: &str = "ลบวิดีโอแล้ว";
    pub const FROM_THE_BIN: &str = "เอาคืนได้จากถังขยะ";

    /// What people have to know about a video that is there.
    pub const LOST_SOUND: &str = "เสียงบางช่วงหายไป เพราะไมค์หรือลำโพงหลุด";
    pub const TOO_LONG: &str = "ครบ 1 ชั่วโมงแล้ว จึงหยุดให้";
    pub const TOO_LARGE: &str = "ไฟล์ใหญ่เท่าที่ทำได้แล้ว จึงหยุดให้";
    pub const DISK_FULL: &str = "ที่ว่างในเครื่องใกล้หมด จึงหยุดให้";
    pub const SCREEN_CHANGED: &str = "หน้าจอเปลี่ยนหรือล็อกอยู่ จึงหยุดให้";
    pub const FALTERED: &str = "เครื่องอัดต่อไม่ไหว จึงหยุดให้";
    pub const NOT_DELETED: &str = "ลบไม่ได้ ปิดแอปที่เปิดวิดีโอนี้ก่อน";
    pub const NOT_OPENED: &str = "เปิดไม่ได้ ลองกดอีกครั้ง";
    pub const FILE_GONE: &str = "หาไฟล์ไม่เจอ อาจย้ายหรือลบไปแล้ว";
    pub const NOTES: [&str; 9] = [
        NOT_OPENED,
        FILE_GONE,
        LOST_SOUND,
        TOO_LONG,
        TOO_LARGE,
        DISK_FULL,
        SCREEN_CHANGED,
        FALTERED,
        NOT_DELETED,
    ];

    /// Why there is no video, and what people can do about it.
    pub const NO_ENCODER: &str = "Windows เครื่องนี้ยังทำไฟล์วิดีโอไม่ได้ ต้องติดตั้ง Media Feature Pack ก่อน";
    pub const NO_MICROPHONE: &str = "ใช้ไมค์ไม่ได้ ดูว่าเสียบอยู่ และ Windows อนุญาตให้แอปใช้ไมค์ แล้วเปิดไมค์ใหม่";
    pub const NO_ROOM: &str = "ที่ว่างในเครื่องเหลือไม่ถึง 1 GB ลบไฟล์ที่ไม่ใช้แล้วลองอีกครั้ง";
    pub const CANNOT_WRITE: &str = "เก็บไฟล์ในโฟลเดอร์ Videos ไม่ได้ ดูว่าเปิดโฟลเดอร์นั้นได้ไหม";
    pub const SCREEN_GONE: &str = "มองไม่เห็นส่วนที่เลือกไว้แล้ว ยกเลิกแล้วเลือกใหม่อีกครั้ง";
    pub const OTHER: &str = "อัดไม่ได้ ลองกดเริ่มอัดอีกครั้ง";
    pub const TROUBLES: [&str; 6] = [
        NO_ENCODER,
        NO_MICROPHONE,
        NO_ROOM,
        CANNOT_WRITE,
        SCREEN_GONE,
        OTHER,
    ];

    pub fn stop_with(key: &str) -> String {
        format!("กด {key} ก็หยุดได้")
    }

    pub fn done(time: &str) -> String {
        format!("เก็บวิดีโอแล้ว {time}")
    }
}

/// Looking at a web page as a phone, a tablet and a desktop see it.
pub mod web {
    use domain::web::{Device, NoAddress, Trouble};

    pub const TITLE: &str = super::menu::WEB;
    pub const HINT: &str = "วางลิงก์เว็บที่อยากดู";
    /// What people type in, and what it says there before they do.
    pub const FIELD: &str = "ลิงก์เว็บ";
    pub const EXAMPLE: &str = "เช่น example.com หรือ localhost:3000";
    pub const OPEN: &str = "เปิดเว็บ";
    pub const OPENING: &str = "กำลังเปิด…";
    pub const CANCEL: &str = "ยกเลิก";
    pub const FORGET: &str = "ลบคุกกี้ การเข้าสู่ระบบ และข้อมูลที่จำไว้ตอนลองเว็บ";
    pub const FORGOTTEN: &str = "ลบข้อมูลที่จำไว้ตอนลองเว็บแล้ว เว็บที่เคยเข้าไว้ต้องเข้าสู่ระบบใหม่";

    pub const RELOAD: &str = "โหลดหน้านี้ใหม่";
    pub const CAPTURE_ONE: &str = "แคปขนาดนี้";
    pub const CAPTURE_ONE_TIP: &str = "แคปทั้งหน้าจนสุด ในขนาดที่ดูอยู่";
    pub const CAPTURE_ALL: &str = "แคปครบ 3 ขนาด";
    pub const CAPTURE_ALL_TIP: &str = "แคปทั้งหน้าจนสุดทุกขนาด แล้ววางทีเดียวได้เลย";
    pub const CLOSE: &str = "ปิดหน้าเว็บนี้";
    pub const UNSAFE: &str = "การเชื่อมต่อกับเว็บนี้ไม่ปลอดภัย คนอื่นอาจแอบดูได้ อย่ากรอกรหัสผ่าน";
    pub const CUT_SHORT: &str = "หน้านี้ยาวมาก จึงแคปได้แค่ช่วงบน";

    pub const fn name(device: Device) -> &'static str {
        match device {
            Device::Phone => "มือถือ",
            Device::Tablet => "แท็บเล็ต",
            Device::Desktop => "เดสก์ท็อป",
        }
    }

    pub fn size(device: Device) -> String {
        let size = device.size();
        format!("{} × {}", size.w, size.h)
    }

    /// The line before its picture in a document.
    pub fn heading(device: Device) -> String {
        format!("{} {}", name(device), size(device))
    }

    /// There is no picture for these devices, and how people get one.
    pub fn missing(devices: impl Iterator<Item = Device>) -> String {
        let names: Vec<_> = devices.map(name).collect();
        let choose = match names[..] {
            [one] => format!("เลือก \"{one}\""),
            _ => "เลือกทีละขนาด".to_owned(),
        };
        let names = names.join("และ");
        format!("ยังไม่มีภาพขนาด{names} {choose} แล้วกด \"{CAPTURE_ONE}\"")
    }

    /// The page is shown smaller than it is on the device.
    pub fn shrunk(device: Device) -> String {
        format!("{} ย่อให้พอดีจอ", name(device))
    }

    /// Which of so many captures is being made.
    pub fn capturing(device: Device, number: usize, of: usize) -> String {
        if of > 1 {
            format!("กำลังแคป {} {number}/{of}", name(device))
        } else {
            format!("กำลังแคป {}", name(device))
        }
    }

    /// Why there is nothing to open yet, and what people can do about it.
    pub const fn refused(why: NoAddress) -> &'static str {
        match why {
            NoAddress::Empty => "ยังไม่มีลิงก์ วางลิงก์เว็บในช่องนี้ก่อน",
            NoAddress::TooLong => "ลิงก์นี้ยาวเกินไป ลองใช้ลิงก์ที่สั้นกว่านี้",
            NoAddress::NotWeb => "ลิงก์นี้ไม่ใช่หน้าเว็บ ใช้ลิงก์ที่ขึ้นต้นด้วย http หรือ https",
            NoAddress::Unclear => "ดูไม่เหมือนลิงก์เว็บ ลองคัดลอกลิงก์มาวางใหม่ให้ครบ",
        }
    }

    /// What went wrong with a page, and what people can do about it.
    pub const fn trouble(trouble: Trouble) -> &'static str {
        match trouble {
            Trouble::NoBrowser => "เครื่องนี้ไม่มี Microsoft Edge ติดตั้ง Edge ก่อน แล้วลองอีกครั้ง",
            Trouble::Forbidden => "เครื่องนี้ตั้งไว้ไม่ให้แอปอื่นใช้ Edge ถ้าเป็นเครื่องขององค์กร ลองถามผู้ดูแลเครื่อง",
            Trouble::TooManyRights => {
                "SnapKub เปิดด้วยสิทธิ์ผู้ดูแลเครื่องอยู่ จึงใช้ Edge ไม่ได้ ปิด SnapKub แล้วเปิดใหม่ตามปกติ"
            }
            Trouble::Offline => "เครื่องนี้ไม่ได้ต่ออินเทอร์เน็ต ต่อแล้วลองอีกครั้ง",
            Trouble::NoSuchName => "หาเว็บนี้ไม่เจอ ดูว่าลิงก์สะกดถูกไหม",
            Trouble::NoAnswer => "เว็บนี้ไม่ตอบ ถ้าเป็นเว็บที่ทำเอง ดูว่าเปิดเซิร์ฟเวอร์ไว้หรือยัง",
            Trouble::NoSafeWay => {
                "เว็บนี้ไม่ตอบแบบเข้ารหัส ถ้าแน่ใจว่าเป็นเว็บนี้ พิมพ์ http:// นำหน้าลิงก์ แล้วเปิดใหม่"
            }
            Trouble::NoPage => "ลิงก์นี้ไม่มีหน้าเว็บให้ดู อาจเป็นไฟล์ให้ดาวน์โหลด ลองใช้ลิงก์อื่น",
            Trouble::NoPicture => "แคปหน้านี้ไม่ได้ ลองโหลดหน้านี้ใหม่ แล้วแคปอีกครั้ง",
            Trouble::Other => "ทำไม่สำเร็จ ลองอีกครั้ง",
        }
    }
}

pub mod notice {
    pub const LONG_FULL: &str = "ภาพยาวเท่าที่ทำได้แล้ว ส่วนที่เหลือแคปต่อเป็นอีกภาพได้เลย";
    pub const CAPTURE_FAILED: &str = "แคปจอไม่ได้ ลองกดอีกครั้ง";
    pub const SET_FULL: &str = "ชุดนี้ครบ 30 ภาพแล้ว ภาพนี้จึงอยู่นอกชุด จบชุดนี้แล้วเริ่มชุดใหม่ได้เลย";
    pub const NOT_KEPT: &str = "เก็บภาพนี้เข้าชุดไม่ได้ ภาพนี้จึงอยู่นอกชุด ดูว่าที่ว่างในเครื่องเหลือพอไหม";
    pub const PAGES_NOT_KEPT: &str = "เก็บภาพเข้าชุดได้ไม่ครบ ดูว่าที่ว่างในเครื่องเหลือพอไหม แล้วแคปอีกครั้ง";
    pub const NO_ROOM_FOR_PAGES: &str =
        "ชุดนี้เหลือที่ไม่พอสำหรับ 3 ภาพ เอาบางภาพออกหรือจบชุดนี้ก่อน แล้วแคปอีกครั้ง";
    pub const WEB_FAILED: &str = "เปิดหน้าลองเว็บไม่ได้ ลองอีกครั้ง";
    pub const SAVE_FAILED: &str = "เปิดหน้าเซฟไม่ได้ ลองกดเซฟอีกครั้ง";
    pub const SAVE_OPEN: &str = "หน้าเซฟยังเปิดอยู่ เซฟหรือปิดหน้านั้นก่อน";
    pub const PLACE_FAILED: &str = "เซฟไว้ที่นี่ไม่ได้ ลองเลือกที่อื่น";

    pub const COPY_FAILED: &str = "คัดลอกไม่ได้ เพราะแอปอื่นใช้คลิปบอร์ดอยู่ ลองกดอีกครั้ง";
    pub const FINISH_FAILED: &str = "คัดลอกภาพที่แก้แล้วไม่ได้ ลองปิดแอปที่ไม่ได้ใช้ แล้วคัดลอกอีกครั้ง";
    pub const PASTE_FAILED: &str = "วางภาพไม่ได้ ลองปิดแอปที่ไม่ได้ใช้ แล้ววางอีกครั้ง";
    pub const BRING_BACK_FULL: &str =
        "ชุดครบ 30 ภาพแล้ว เอาภาพที่เอาออกกลับมาไม่ได้ แคปภาพนั้นใหม่ในชุดใหม่ได้เลย";
    pub const EDIT_FAILED: &str = "เปิดภาพนี้แก้ไขไม่ได้ ลองอีกครั้ง";
    pub const TOO_LARGE: &str = "ภาพนี้ใหญ่เกินกว่าจะใส่พื้นหลัง ลองครอปให้เล็กลงก่อน";
    pub const TOO_MANY_MARKS: &str = "ภาพนี้ใส่ครบ 500 ชิ้นแล้ว ลบบางชิ้นออกก่อน";
    pub const TOO_MANY_PICTURES: &str = "ใส่รูปเพิ่มไม่ได้ เพราะรูปที่ใส่ไว้รวมกันใหญ่เกินไป ลบบางรูปออกก่อน";
    pub const BROWSE_OPEN: &str = "หน้าเลือกรูปยังเปิดอยู่ เลือกหรือปิดหน้านั้นก่อน";
    pub const BROWSE_FAILED: &str = "เปิดหน้าเลือกรูปไม่ได้ ลองกดอีกครั้ง";
    pub const PLACE_PICTURE_FAILED: &str = "ใส่รูปไม่ได้ ลองปิดแอปที่ไม่ได้ใช้ แล้วใส่อีกครั้ง";
    pub const PICTURE_UNREADABLE: &str = "เปิดรูปนี้ไม่ได้ ไฟล์อาจเสียหรือไม่ใช่รูปภาพ ลองเลือกรูปอื่น";
    pub const PICTURE_TOO_LARGE: &str = "รูปนี้ใหญ่เกินไป เลือกรูปที่เล็กกว่านี้";
    pub const KEEP_FAILED: &str = "เก็บภาพที่แก้แล้วไม่ได้ ดูว่าที่ว่างในเครื่องเหลือพอไหม";
    pub const TOO_MANY_PINS: &str = "ปักครบ 20 ภาพแล้ว เลิกปักบางภาพก่อน";
    pub const PIN_FAILED: &str = "ปักภาพไม่ได้ ลองอีกครั้ง";
    pub const READ_FAILED: &str = "ดึงข้อความไม่ได้ ลองกดอีกครั้ง";
    pub const FIND_FAILED: &str = "หาข้อมูลลับให้ไม่ได้ ลองกดอีกครั้ง หรือลากปิดเอง";
    pub const STILL_FINDING: &str = "ยังหาข้อมูลลับไม่เสร็จ รอสักครู่ หรือกดหยุดก่อน";
    pub const FOUND_NOTHING: &str = "ไม่เจอเบอร์ อีเมล หรือเลขสำคัญ ตรวจดูอีกครั้ง ชื่อกับที่อยู่ต้องปิดเอง";
    pub const FOUND_NO_MORE: &str = "ไม่เจอเพิ่ม ตรวจดูอีกครั้งก่อนส่ง ชื่อกับที่อยู่ต้องปิดเอง";
    /// A part of the picture could not be read.
    pub const FOUND_NOTHING_THERE: &str = "ไม่เจอข้อมูลลับ แต่อ่านภาพได้ไม่ครบ ตรวจให้ทั่วก่อนส่ง";
    pub const AUTOSTART_FAILED: &str = "ตั้งค่า \"เปิดเองเมื่อเปิดเครื่อง\" ไม่ได้ ลองอีกครั้ง";
    pub const KEY_STAYS: &str = "เปลี่ยนให้ไม่ได้ ปิดสวิตช์ที่มีคำว่า Print Screen ในหน้าที่เปิดขึ้นมาแทน";

    /// Never says that the picture is safe now.
    pub fn covered(places: usize) -> String {
        format!("ปิดให้ {places} จุดแล้ว ตรวจดูอีกครั้งก่อนส่ง ชื่อกับที่อยู่ต้องปิดเอง")
    }

    pub fn covered_partly(places: usize) -> String {
        format!("ปิดให้ {places} จุดแล้ว แต่อ่านภาพได้ไม่ครบ ตรวจให้ทั่วก่อนส่ง")
    }

    pub fn left_out(steps: &[usize]) -> String {
        let steps: Vec<_> = steps.iter().map(usize::to_string).collect();
        format!("วางภาพที่ {} ไม่ได้ ลองเอาออกจากชุดแล้วแคปใหม่", steps.join(", "))
    }
    pub const CANNOT_START: &str = "เปิด SnapKub ไม่ได้ ลองเปิดเครื่องใหม่แล้วเปิดแอปอีกครั้ง";
}

pub mod overlay {
    /// What a capture screen is called.
    pub const TITLE: &str = "เลือกส่วนที่จะแคป กด Enter เอาทั้งจอ กด Tab แคปแบบเลื่อน กด Esc ยกเลิก";
    pub const LONG_TITLE: &str =
        "แคปแบบเลื่อน เลือกส่วนที่เลื่อนได้ ภาพเริ่มจากที่เห็นอยู่ กด Enter เอาทั้งจอ กด Tab อัดวิดีโอ กด Esc ยกเลิก";
    pub const VIDEO_TITLE: &str = "อัดวิดีโอ เลือกส่วนที่จะอัด กด Enter เอาทั้งจอ กด Tab แคปปกติ กด Esc ยกเลิก";
    pub const DRAG: &str = "ลากเลือก หรือคลิกเอาทั้งหน้าต่าง";
    pub const DRAG_LONG: &str = "ลากคลุมหรือคลิกส่วนที่จะเลื่อน";
    pub const DRAG_VIDEO: &str = "ลากคลุมหรือคลิกส่วนที่จะอัด";
    pub const ENTER: &str = "Enter";
    pub const WHOLE: &str = "ทั้งจอ";
    pub const TAB: &str = "Tab";
    /// The ways to take a picture. Tab goes from one to the next.
    pub const LONG: &str = "แคปแบบเลื่อน";
    pub const SEEN: &str = "แคปปกติ";
    pub const VIDEO: &str = "อัดวิดีโอ";
    pub const ESC: &str = "Esc";
    pub const CANCEL: &str = "ยกเลิก";
    pub const SNIPPED: &str = "ฉับ";

    /// On a button, next to a clock.
    pub fn later(seconds: u8) -> String {
        format!("{seconds} วิ")
    }

    /// What such a button does.
    pub fn later_hint(seconds: u8) -> String {
        format!("อีก {seconds} วินาทีค่อยหยุดจอ")
    }

    /// How long it gets is not known before it is scrolled.
    pub fn width(pixels: i32) -> String {
        format!("กว้าง {pixels}")
    }
}

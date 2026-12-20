//! This test program once more, as a process of its own: a panel and the screen reader that looks at
//! it are never in the same program. The other one gets its orders line by line and answers each.

use std::{
    env,
    io::{BufRead, BufReader, Read, Write, stdin},
    os::windows::io::AsRawHandle,
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{Receiver, channel},
    time::{Duration, Instant},
};

use windows::Win32::Foundation::{HANDLE, NTSTATUS};

use crate::{Answer, PATIENCE};

/// Says which part the new process plays.
const PART: &str = "SNAPKUB_TEST_PART";
/// Tells an answer from what the test runner prints itself.
const MARK: &str = ">> ";

pub struct Apart {
    child: Child,
    orders: Option<ChildStdin>,
    answers: Receiver<String>,
}

impl Drop for Apart {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Apart {
    pub fn start(part: &str) -> Answer<Self> {
        let role = "parts::plays_a_part_for_another_test";
        let mut child = Command::new(env::current_exe()?)
            .args(["--exact", role, "--nocapture"])
            .env(PART, part)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let out = child.stdout.take();
        Ok(Self {
            orders: child.stdin.take(),
            child,
            answers: listen(out.ok_or("no way to hear the other process")?),
        })
    }

    /// Gives an order, and waits until it is done.
    pub fn ask(&mut self, order: &str) -> Answer<String> {
        let orders = self.orders.as_mut().ok_or("the other process is going")?;
        writeln!(orders, "{order}")?;
        let answer = self.answers.recv_timeout(PATIENCE);
        Ok(answer.map_err(|_| format!("the other process did not {order}"))?)
    }

    /// Stops every thread of it where it is, as if it hung.
    pub fn freeze(&self) -> Answer<()> {
        windows_core::link!("ntdll.dll" "system" fn NtSuspendProcess(process: HANDLE) -> NTSTATUS);
        // SAFETY: the process has not been waited for, so the handle is still good.
        unsafe { NtSuspendProcess(HANDLE(self.child.as_raw_handle())) }.ok()?;
        Ok(())
    }

    /// Lets it come to its end by itself.
    pub fn finish(mut self) -> Answer<()> {
        self.orders = None;
        let began = Instant::now();
        while began.elapsed() < PATIENCE {
            if let Some(end) = self.child.try_wait()? {
                let failed = || "the other process failed".into();
                return end.success().then_some(()).ok_or_else(failed);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        Err("the other process does not end".into())
    }
}

/// Every answer, as it comes.
fn listen(to: impl Read + Send + 'static) -> Receiver<String> {
    let (tell, answers) = channel();
    std::thread::spawn(move || {
        for line in BufReader::new(to).lines().map_while(Result::ok) {
            let Some((_, answer)) = line.split_once(MARK) else {
                continue;
            };
            if tell.send(answer.to_owned()).is_err() {
                return;
            }
        }
    });
    answers
}

/// The part this process has to play, if it is not here for the tests themselves.
pub fn part() -> Option<String> {
    env::var(PART).ok()
}

/// Does what it is told until there are no more orders.
pub fn follow_orders(mut act: impl FnMut(&[&str]) -> Answer<String>) -> Answer<()> {
    for line in stdin().lines() {
        let line = line?;
        let words: Vec<&str> = line.split(' ').collect();
        println!("{MARK}{}", act(&words)?);
    }
    Ok(())
}

//! Start a program as an independent app: CreateProcessW with handle
//! inheritance OFF, so the app never holds ZENO's pipes, files or console
//! (std::process always inherits inheritable handles on Windows: an app
//! started that way kept a caller's output pipe open until it exited).

use windows::core::{HSTRING, PWSTR};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Threading::{CreateProcessW, CREATE_UNICODE_ENVIRONMENT, PROCESS_INFORMATION, STARTUPINFOW};

/// Quote one argument by the rules CommandLineToArgvW reverses.
pub fn quote_arg(a: &str) -> String {
    if !a.is_empty() && !a.chars().any(|c| c == ' ' || c == '\t' || c == '"') {
        return a.to_string();
    }
    let mut out = String::from("\"");
    let mut backslashes = 0usize;
    for c in a.chars() {
        match c {
            '\\' => backslashes += 1,
            '"' => {
                out.push_str(&"\\".repeat(backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            _ => {
                out.push_str(&"\\".repeat(backslashes));
                out.push(c);
                backslashes = 0;
            }
        }
    }
    out.push_str(&"\\".repeat(backslashes * 2));
    out.push('"');
    out
}

/// Start `exe` (an absolute path) with `args`. Returns the new process id.
pub fn spawn_detached(exe: &std::path::Path, args: &[&str]) -> Result<u32, String> {
    let mut line = quote_arg(&exe.to_string_lossy());
    for a in args {
        line.push(' ');
        line.push_str(&quote_arg(a));
    }
    let mut buf: Vec<u16> = line.encode_utf16().chain(std::iter::once(0)).collect();
    let app = HSTRING::from(exe.as_os_str());
    let si = STARTUPINFOW { cb: std::mem::size_of::<STARTUPINFOW>() as u32, ..Default::default() };
    let mut pi = PROCESS_INFORMATION::default();
    unsafe {
        CreateProcessW(&app, Some(PWSTR(buf.as_mut_ptr())), None, None, false, CREATE_UNICODE_ENVIRONMENT, None, None, &si, &mut pi).map_err(|e| e.message())?;
        let pid = pi.dwProcessId;
        let _ = CloseHandle(pi.hThread);
        let _ = CloseHandle(pi.hProcess);
        Ok(pid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_are_quoted_for_command_line_to_argv() {
        assert_eq!(quote_arg("C:\\x\\a.exe"), "C:\\x\\a.exe");
        assert_eq!(quote_arg("C:\\Program Files\\a"), "\"C:\\Program Files\\a\"");
        assert_eq!(quote_arg("C:\\dir with space\\"), "\"C:\\dir with space\\\\\"");
        assert_eq!(quote_arg("a\"b"), "\"a\\\"b\"");
        assert_eq!(quote_arg(""), "\"\"");
    }
}

use std::io::Write;

pub fn line(message: impl AsRef<str>) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{}", message.as_ref());
    let _ = out.flush();
}

pub fn error(message: impl AsRef<str>) {
    let mut out = std::io::stderr().lock();
    let _ = writeln!(out, "{}", message.as_ref());
    let _ = out.flush();
}

pub fn raw(text: impl AsRef<str>) {
    let mut out = std::io::stdout().lock();
    let _ = write!(out, "{}", text.as_ref());
    let _ = out.flush();
}

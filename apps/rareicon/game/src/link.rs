/// Whatever this desktop calls "open a link". No crate for it: three commands,
/// none of which this game needs to abstract over. Only a web link is opened.
pub fn open(url: &str) -> std::io::Result<()> {
    if !is_web(url) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "only an http or https link is opened",
        ));
    }
    #[cfg(target_os = "macos")]
    let mut command = std::process::Command::new("open");
    // Not `cmd /C start`: cmd reads `&` in a query string as the end of the
    // command and runs what follows. This takes the link as one argument.
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut command = std::process::Command::new("rundll32");
        command.arg("url.dll,FileProtocolHandler");
        command
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = std::process::Command::new("xdg-open");

    command.arg(url).spawn().map(|_| ())
}

fn is_web(url: &str) -> bool {
    let lower = url.trim_start().to_ascii_lowercase();
    (lower.starts_with("https://") || lower.starts_with("http://"))
        && !url.chars().any(char::is_control)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_web_link_is_opened() {
        assert!(is_web(
            "https://x.supabase.co/auth/v1/authorize?provider=discord&redirect_to=http%3A"
        ));
        assert!(is_web("http://127.0.0.1:4000/cb"));
        assert!(!is_web("file:///etc/passwd"));
        assert!(!is_web("calc.exe"));
        assert!(!is_web("https://a.b/\n& calc"));
    }
}

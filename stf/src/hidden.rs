//! Start background console tools without flashing a command window.

use std::ffi::OsStr;
use std::process::Command;

/// `CREATE_NO_WINDOW`. Console programs started from the GUI must use this.
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn hidden_command(program: impl AsRef<OsStr>) -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut command = Command::new(program);
        command.creation_flags(CREATE_NO_WINDOW);
        command
    }
    #[cfg(not(windows))]
    {
        Command::new(program)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn create_no_window_flag_is_the_windows_value() {
        assert_eq!(CREATE_NO_WINDOW, 0x0800_0000);
        let command = hidden_command("fltmc");
        assert_eq!(command.get_program(), "fltmc");
    }

    #[test]
    fn source_files_do_not_start_background_commands_directly() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut leftovers = Vec::new();
        visit(&root, &mut leftovers);
        assert!(
            leftovers.is_empty(),
            "background commands must use hidden_command: {}",
            leftovers.join(", ")
        );
    }

    fn visit(dir: &Path, leftovers: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                visit(&path, leftovers);
                continue;
            }
            if path.extension().and_then(|ext| ext.to_str()) != Some("rs") {
                continue;
            }
            if path.file_name().and_then(|name| name.to_str()) == Some("hidden.rs") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            if text.contains("Command::new") {
                leftovers.push(path.display().to_string());
            }
        }
    }
}

//! Runs a program without a window, without input and without secrets, and ends it together with
//! everything it started.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

use super::place::plain;
use crate::program_family::{Family, Room};

/// Kept from the start and from the end of what a program prints.
const HEAD: usize = 3_000;
const TAIL: usize = 5_000;
/// A program that is gone can leave children behind that hold its output open.
const LAST_WORDS: Duration = Duration::from_secs(2);

/// What a program may know about its surroundings. Everything else, such as keys and tokens, is
/// kept from it.
pub const ENVIRONMENT: &str = "PATH PATHEXT SystemRoot SystemDrive WINDIR COMSPEC TEMP TMP USERPROFILE \
    HOMEDRIVE HOMEPATH APPDATA LOCALAPPDATA ProgramData ProgramFiles ProgramFiles(x86) \
    CommonProgramFiles CommonProgramFiles(x86) NUMBER_OF_PROCESSORS PROCESSOR_ARCHITECTURE \
    PROCESSOR_IDENTIFIER OS HOME CARGO_HOME RUSTUP_HOME RUSTUP_TOOLCHAIN RUSTFLAGS INCLUDE LIB \
    LIBPATH VCINSTALLDIR VSINSTALLDIR VCToolsInstallDir VCToolsVersion WindowsSdkDir \
    WindowsSDKVersion UCRTVersion UniversalCRTSdkDir WindowsSdkBinPath VSCMD_ARG_TGT_ARCH \
    VSCMD_ARG_HOST_ARCH VSCMD_VER";

pub struct Finished {
    /// `None` when it was ended from outside.
    pub code: Option<i32>,
    pub too_slow: bool,
    /// Errors first, because compilers put what matters there.
    pub output: String,
}

/// Where a program is, from the system's list of program folders. One inside the project or
/// beside this window is refused, because the model could have written it.
pub fn find(program: &str, project: &Path) -> Result<PathBuf, String> {
    let own = std::env::current_exe().ok().and_then(|own| own.parent().map(Path::to_owned));
    let refused: Vec<_> =
        [Some(project.to_owned()), own].into_iter().flatten().flat_map(|path| path.canonicalize()).collect();
    // Only a real program. A .cmd file with the same name would be a script.
    let name = match cfg!(windows) && !program.to_lowercase().ends_with(".exe") {
        true => format!("{program}.exe"),
        false => program.to_owned(),
    };
    let folders = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&folders)
        .filter(|folder| folder.is_absolute())
        .map(|folder| folder.join(&name))
        .filter(|path| path.is_file())
        .find(|path| {
            path.canonicalize().is_ok_and(|real| !refused.iter().any(|folder| real.starts_with(folder)))
        })
        .ok_or_else(|| format!("{program} is not installed, or not in PATH."))
}

pub fn run(
    program: &Path,
    arguments: &[String],
    place: &Path,
    most: Duration,
    cancel: &AtomicBool,
) -> Result<Finished, String> {
    let known = |name: &str| ENVIRONMENT.split_whitespace().any(|known| known.eq_ignore_ascii_case(name));
    let mut command = Command::new(plain(program));
    command
        .args(arguments)
        .current_dir(plain(place))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env_clear()
        .envs(std::env::vars_os().filter(|(name, _)| known(&name.to_string_lossy())))
        .env("NO_COLOR", "1")
        .env("CARGO_TERM_COLOR", "never")
        .env("CARGO_NET_OFFLINE", "true");
    let mut family = Family::start(&mut command, Room::Tool)?;
    let errors = collect(family.child.stderr.take());
    let output = collect(family.child.stdout.take());

    let started = Instant::now();
    let mut too_slow = false;
    let status = loop {
        if let Some(status) = family.child.try_wait().map_err(|error| error.to_string())? {
            break Some(status);
        }
        too_slow = started.elapsed() >= most;
        if too_slow || cancel.load(Ordering::Relaxed) {
            break None;
        }
        std::thread::sleep(Duration::from_millis(15));
    };
    // Also after a normal end, so nothing goes on in the background.
    family.end();
    let until = Instant::now() + LAST_WORDS;
    let mut all = String::new();
    for part in [errors, output] {
        let text = part.recv_timeout(until.saturating_duration_since(Instant::now())).unwrap_or_default();
        if !text.trim().is_empty() {
            all.push_str(text.trim_end());
            all.push('\n');
        }
    }
    Ok(Finished { code: status.and_then(|status| status.code()), too_slow, output: all })
}

/// Read everything, so the program never waits, but keep only the start and the end.
fn collect(source: Option<impl Read + Send + 'static>) -> Receiver<String> {
    let (send, receive) = channel();
    std::thread::spawn(move || {
        let (mut head, mut tail) = (Vec::new(), Vec::new());
        let mut skipped = false;
        let mut piece = [0; 8192];
        let mut source = source.into_iter();
        if let Some(mut source) = source.next() {
            while let Ok(length @ 1..) = source.read(&mut piece) {
                let room = (HEAD - head.len()).min(length);
                head.extend_from_slice(&piece[..room]);
                tail.extend_from_slice(&piece[room..length]);
                if tail.len() > 2 * TAIL {
                    tail.drain(..tail.len() - TAIL);
                    skipped = true;
                }
            }
        }
        if tail.len() > TAIL {
            tail.drain(..tail.len() - TAIL);
            skipped = true;
        }
        let gap = if skipped { "\n[… left out …]\n" } else { "" };
        if !skipped {
            // One piece, so a letter that lies across the border stays whole.
            head.append(&mut tail);
        }
        let words = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
        let text = words(&head) + gap + &words(&tail);
        let _ = send.send(text.replace("\r\n", "\n"));
    });
    receive
}

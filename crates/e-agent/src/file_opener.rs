use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Mutex},
};

use anyhow::{bail, ensure, Context, Result};
use e_tui::file_opener::{Editor, FileOpenerConfig, Handler, Variable};
use tokio::sync::mpsc;
use url::Url;

mod panes;

pub(crate) fn run_pane_helper() -> Result<()> {
    panes::run_pane_helper()
}

pub(crate) struct LocalFile {
    path: PathBuf,
    cwd: PathBuf,
}

pub(crate) enum Request {
    Open {
        destination: Arc<str>,
        cwd: PathBuf,
        config: FileOpenerConfig,
    },
    Choose {
        file: LocalFile,
        editor: Editor,
        config_path: PathBuf,
    },
    Count,
    Close,
}

pub(crate) enum Opened {
    Done,
    ChooseEditor(LocalFile),
}

pub(crate) struct Completion {
    pub result: Result<Opened>,
    pub saved: Option<FileOpenerConfig>,
    pub count: usize,
}

pub(crate) struct Worker {
    tx: mpsc::Sender<Request>,
    rx: mpsc::Receiver<Completion>,
    _warm_owner: Option<panes::WarmOwner>,
}

impl Worker {
    pub fn start() -> std::io::Result<Self> {
        Self::start_with_prewarm(false)
    }

    pub fn start_with_prewarm(prewarm: bool) -> std::io::Result<Self> {
        let (warm_owner, engine) = if let Some((owner, reserve)) =
            prewarm.then(|| panes::WarmOwner::start().ok()).flatten()
        {
            (Some(owner), panes::PaneEngine::with_reserve(reserve))
        } else {
            (None, panes::PaneEngine::default())
        };
        let (tx, mut requests) = mpsc::channel(1);
        let (completed, rx) = mpsc::channel(1);
        std::thread::Builder::new()
            .name("file-opener".into())
            .spawn(move || {
                let mut panes = engine;
                while let Some(request) = requests.blocking_recv() {
                    if completed.is_closed() {
                        break;
                    }
                    let (result, saved) = execute(request, &mut panes);
                    let completion = Completion {
                        result,
                        saved,
                        count: panes.count(),
                    };
                    if completed.blocking_send(completion).is_err() {
                        break;
                    }
                }
            })?;
        Ok(Self {
            tx,
            rx,
            _warm_owner: warm_owner,
        })
    }

    pub fn request(&self, request: Request) -> bool {
        self.tx.try_send(request).is_ok()
    }

    pub async fn next(&mut self) -> Option<Completion> {
        self.rx.recv().await
    }
}

fn execute(
    request: Request,
    panes: &mut panes::PaneEngine,
) -> (Result<Opened>, Option<FileOpenerConfig>) {
    let result = match request {
        Request::Count => Ok(Opened::Done),
        Request::Close => panes.close_owned().map(|()| Opened::Done),
        Request::Open {
            destination,
            cwd,
            config,
        } => open(&destination, &cwd, &config, panes),
        Request::Choose {
            file,
            editor,
            config_path,
        } => {
            match file
                .verify()
                .and_then(|_| save_editor(&config_path, editor))
            {
                Ok(saved) => {
                    let routes = saved.routes().expect("saved editor config is validated");
                    let result = launch(&routes.handlers[editor.id()], editor.id(), &file, panes)
                        .map(|()| Opened::Done);
                    return (result, Some(saved));
                }
                Err(error) => Err(error),
            }
        }
    };
    (result, None)
}

enum Target {
    Web(Url),
    Local(LocalFile),
}

fn target(destination: &str, cwd: &Path) -> Result<Target> {
    ensure!(
        !destination.is_empty() && !destination.chars().any(char::is_control),
        "Invalid link destination"
    );
    let drive = destination.as_bytes().get(1) == Some(&b':')
        && destination.as_bytes()[0].is_ascii_alphabetic();
    let scheme = destination.split_once(':').and_then(|(prefix, _)| {
        (!drive
            && prefix.starts_with(|c: char| c.is_ascii_alphabetic())
            && prefix
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'-' | b'.')))
        .then_some(prefix)
    });
    let path = match scheme {
        Some(scheme)
            if scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https") =>
        {
            return Ok(Target::Web(
                Url::parse(destination).context("Invalid browser URL")?,
            ));
        }
        Some(scheme) if scheme.eq_ignore_ascii_case("file") => {
            ensure!(
                destination[scheme.len() + 1..].starts_with('/'),
                "A file URI must contain an absolute path"
            );
            let url = Url::parse(destination).context("Invalid file URI")?;
            ensure!(
                url.host_str()
                    .is_none_or(|host| host.eq_ignore_ascii_case("localhost")),
                "Remote file authorities are not supported"
            );
            ensure!(
                url.query().is_none() && url.fragment().is_none(),
                "File URI queries and fragments are not supported"
            );
            url.to_file_path()
                .map_err(|()| anyhow::anyhow!("File URI cannot be represented as a native path"))?
        }
        Some(_) => bail!("Unsupported link scheme"),
        None => {
            ensure!(
                !drive || cfg!(windows),
                "Windows drive paths are not supported on this platform"
            );
            PathBuf::from(destination)
        }
    };
    let path = match path.components().next() {
        Some(std::path::Component::Prefix(prefix)) => {
            ensure!(
                matches!(prefix.kind(), std::path::Prefix::Disk(_)) && path.is_absolute(),
                "Only absolute local drive paths are supported"
            );
            path
        }
        _ if path.is_absolute() => path,
        _ => {
            ensure!(!path.has_root(), "A drive-relative path is not supported");
            ensure!(
                cwd.is_absolute(),
                "The conversation has no absolute execution directory"
            );
            cwd.join(path)
        }
    };
    ensure!(
        !path
            .as_os_str()
            .to_string_lossy()
            .chars()
            .any(char::is_control),
        "File path contains a control character"
    );
    if cfg!(windows) {
        ensure!(
            matches!(path.components().next(), Some(std::path::Component::Prefix(prefix)) if matches!(prefix.kind(), std::path::Prefix::Disk(_))),
            "Only local drive paths are supported"
        );
        for component in path.components() {
            if let std::path::Component::Normal(name) = component {
                let name = name.to_string_lossy();
                ensure!(
                    !name.contains(':')
                        && !name.ends_with(['.', ' '])
                        && !reserved_windows_name(&name),
                    "File path uses a Windows device name, stream or ambiguous spelling"
                );
            }
        }
    }
    Ok(Target::Local(LocalFile {
        path,
        cwd: cwd.to_path_buf(),
    }))
}

fn reserved_windows_name(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim_end()
        .to_ascii_uppercase();
    matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].into_iter().any(|prefix| {
        stem.strip_prefix(prefix).is_some_and(|suffix| {
            matches!(
                suffix,
                "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    })
}

impl LocalFile {
    fn verify(&self) -> Result<fs::Metadata> {
        let metadata = fs::metadata(&self.path).context("Inspect the linked file")?;
        ensure!(
            metadata.is_file(),
            "The link does not target a regular file"
        );
        Ok(metadata)
    }
}

fn open(
    destination: &str,
    cwd: &Path,
    config: &FileOpenerConfig,
    panes: &mut panes::PaneEngine,
) -> Result<Opened> {
    let routes = config
        .routes()
        .map_err(|error| anyhow::anyhow!("{error}"))?;
    ensure!(routes.enabled, "File opener is disabled");
    let file = match target(destination, cwd)? {
        Target::Web(url) => {
            open_system(url.as_str().as_ref())?;
            return Ok(Opened::Done);
        }
        Target::Local(file) => file,
    };
    let metadata = file.verify()?;
    let basename = file
        .path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    let extension = extension(&file.path);
    let id = if let Some(id) = routes.association(basename, extension) {
        id
    } else {
        ensure!(
            !protected(&file.path, &metadata)?,
            "Potentially executable file; configure an explicit association to open it"
        );
        if inside_herdr() && is_text(&file.path)? {
            let Some(editor) = routes.preferred_editor else {
                return Ok(Opened::ChooseEditor(file));
            };
            editor.id()
        } else {
            routes.default.as_str()
        }
    };
    launch(&routes.handlers[id], id, &file, panes)?;
    Ok(Opened::Done)
}

pub(crate) fn inside_herdr() -> bool {
    std::env::var("HERDR_ENV").as_deref() == Ok("1")
        && std::env::var_os("HERDR_PANE_ID").is_some_and(|pane| !pane.is_empty())
}

fn extension(path: &Path) -> &str {
    path.extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
}

fn protected(path: &Path, metadata: &fs::Metadata) -> Result<bool> {
    fn dangerous_suffix(path: &Path) -> bool {
        matches!(
            extension(path).to_ascii_lowercase().as_str(),
            "alias"
                | "app"
                | "application"
                | "appimage"
                | "appref-ms"
                | "bat"
                | "bin"
                | "cmd"
                | "com"
                | "cpl"
                | "command"
                | "desktop"
                | "diagcab"
                | "dll"
                | "dmg"
                | "exe"
                | "hta"
                | "inf"
                | "ins"
                | "isp"
                | "jar"
                | "jse"
                | "ksh"
                | "lnk"
                | "msc"
                | "msi"
                | "msp"
                | "mst"
                | "pif"
                | "pkg"
                | "ps1"
                | "ps1xml"
                | "ps2"
                | "psc1"
                | "rdp"
                | "reg"
                | "run"
                | "scf"
                | "scr"
                | "sct"
                | "search-ms"
                | "searchconnector-ms"
                | "settingcontent-ms"
                | "shb"
                | "shs"
                | "url"
                | "vb"
                | "vbe"
                | "vbs"
                | "webloc"
                | "website"
                | "ws"
                | "wsc"
                | "wsf"
                | "wsh"
        ) || cfg!(windows)
            && matches!(
                extension(path).to_ascii_lowercase().as_str(),
                "js" | "mjs" | "pl" | "py" | "pyw" | "rb" | "sh" | "zsh" | "fish" | "psd1" | "psm1"
            )
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o111 != 0 {
            return Ok(true);
        }
    }
    #[cfg(not(unix))]
    let _ = metadata;
    Ok(dangerous_suffix(path)
        || dangerous_suffix(
            &fs::canonicalize(path).context("Inspect the linked file's final name")?,
        ))
}

fn is_text(path: &Path) -> Result<bool> {
    const SAMPLE: usize = 8192;
    let mut options = File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK);
    }
    let file = options.open(path).context("Read the linked file type")?;
    ensure!(
        file.metadata()?.is_file(),
        "The link no longer targets a regular file"
    );
    let mut bytes = Vec::with_capacity(SAMPLE + 1);
    file.take(SAMPLE as u64 + 1)
        .read_to_end(&mut bytes)
        .context("Read the linked file type")?;
    let truncated = bytes.len() > SAMPLE;
    bytes.truncate(SAMPLE);
    fn text(c: char) -> bool {
        !c.is_control() || matches!(c, '\t' | '\n' | '\r' | '\x0c')
    }
    if let Some(without_bom) = bytes
        .strip_prefix(&[0xff, 0xfe, 0, 0])
        .or_else(|| bytes.strip_prefix(&[0, 0, 0xfe, 0xff]))
    {
        let little_endian = bytes[0] == 0xff;
        let chunks = without_bom.chunks_exact(4);
        if !truncated && !chunks.remainder().is_empty() {
            return Ok(false);
        }
        return Ok(chunks
            .map(|chunk| {
                let unit = <[u8; 4]>::try_from(chunk).expect("four byte chunk");
                if little_endian {
                    u32::from_le_bytes(unit)
                } else {
                    u32::from_be_bytes(unit)
                }
            })
            .all(|unit| char::from_u32(unit).is_some_and(text)));
    }
    if let Some(without_bom) = bytes
        .strip_prefix(&[0xff, 0xfe])
        .or_else(|| bytes.strip_prefix(&[0xfe, 0xff]))
    {
        let little_endian = bytes[0] == 0xff;
        let chunks = without_bom.chunks_exact(2);
        if !truncated && !chunks.remainder().is_empty() {
            return Ok(false);
        }
        let mut chars = char::decode_utf16(chunks.map(|chunk| {
            let unit = [chunk[0], chunk[1]];
            if little_endian {
                u16::from_le_bytes(unit)
            } else {
                u16::from_be_bytes(unit)
            }
        }))
        .peekable();
        while let Some(decoded) = chars.next() {
            match decoded {
                Ok(c) if text(c) => {}
                Err(error)
                    if truncated
                        && (0xd800..=0xdbff).contains(&error.unpaired_surrogate())
                        && chars.peek().is_none() => {}
                _ => return Ok(false),
            }
        }
        return Ok(true);
    }
    let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes);
    Ok(match std::str::from_utf8(bytes) {
        Ok(s) => s.chars().all(text),
        Err(error) if truncated && error.error_len().is_none() => {
            std::str::from_utf8(&bytes[..error.valid_up_to()]).is_ok_and(|s| s.chars().all(text))
        }
        Err(_) => false,
    })
}

fn launch(
    handler: &Handler,
    id: &str,
    file: &LocalFile,
    panes: &mut panes::PaneEngine,
) -> Result<()> {
    match handler {
        Handler::Disabled(message) => bail!("{message}"),
        Handler::System => open_system(file.path.as_os_str()),
        Handler::External(template) => {
            let args = template
                .expand(|variable| match variable {
                    Variable::File => file.path.to_str(),
                    Variable::Filename => file.path.file_name()?.to_str(),
                    Variable::Extension => Some(extension(&file.path)),
                    Variable::Directory => file.path.parent()?.to_str(),
                    Variable::Cwd => file.cwd.to_str(),
                    Variable::Handler => Some(id),
                    _ => None,
                })
                .map_err(anyhow::Error::msg)?;
            #[cfg(windows)]
            ensure!(!matches!(extension(Path::new(&template.program)).to_ascii_lowercase().as_str(), "cmd" | "bat"), "External commands require a directly executable program; use an explicit shell command if needed");
            let mut cmd = Command::new(&template.program);
            cmd.args(args).current_dir(&file.cwd);
            let child = detached(&mut cmd)
                .spawn()
                .with_context(|| format!("Launch external handler {id}"))?;
            reap(child);
            Ok(())
        }
        Handler::Pane(handler) => {
            ensure!(
                inside_herdr(),
                "This file handler requires e to run inside Herdr"
            );
            panes.open(id, handler, &file.path, &file.cwd)
        }
    }
}

fn detached(command: &mut Command) -> &mut Command {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::{CREATE_NEW_PROCESS_GROUP, DETACHED_PROCESS};
        command.creation_flags(CREATE_NEW_PROCESS_GROUP | DETACHED_PROCESS);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    command
}

fn reap(mut child: std::process::Child) {
    #[cfg(unix)]
    let _ = std::thread::Builder::new()
        .name("file-opener-reaper".into())
        .spawn(move || child.wait());
    #[cfg(not(unix))]
    let _ = &mut child;
}

#[cfg(windows)]
fn open_system(target: &std::ffi::OsStr) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let target = target.encode_wide().chain([0]).collect::<Vec<_>>();
    ensure!(
        !target[..target.len() - 1].contains(&0),
        "Link contains a null character"
    );
    let verb = "open\0".encode_utf16().collect::<Vec<_>>();
    let status = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    ensure!(
        status as isize > 32,
        "System opener refused the link (code {})",
        status as isize
    );
    Ok(())
}

#[cfg(not(windows))]
fn open_system(target: &std::ffi::OsStr) -> Result<()> {
    use std::time::{Duration, Instant};
    let mut command = Command::new(if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    });
    let mut child = detached(command.arg(target))
        .spawn()
        .context("Start the system opener")?;
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        if let Some(status) = child.try_wait()? {
            ensure!(status.success(), "System opener failed ({status})");
            return Ok(());
        }
        if Instant::now() >= deadline {
            reap(child);
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

pub(crate) static CONFIG_WRITE: Mutex<()> = Mutex::new(());

fn save_editor(path: &Path, editor: Editor) -> Result<FileOpenerConfig> {
    let _guard = CONFIG_WRITE.lock().unwrap();
    let source = match fs::read_to_string(path) {
        Ok(source) => source,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error).context("Read shared frontend config"),
    };
    let mut document = source
        .parse::<toml_edit::DocumentMut>()
        .context("Parse shared frontend config")?;
    let opener = document
        .entry("file_opener")
        .or_insert(toml_edit::Item::Table(toml_edit::Table::new()));
    let opener = opener
        .as_table_like_mut()
        .context("file_opener is not a table")?;
    opener.insert("preferred_editor", toml_edit::value(editor.id()));
    let patched = document.to_string();
    let validated = e_tui::Config::from_user_toml(&patched)
        .map_err(anyhow::Error::msg)
        .context("Validate shared frontend config")?;
    ensure!(
        validated
            .file_opener
            .routes()
            .is_ok_and(|routes| routes.enabled && routes.preferred_editor == Some(editor)),
        "The selected editor is disabled or invalid in the current shared config"
    );
    let directory = path.parent().context("Invalid frontend config path")?;
    fs::create_dir_all(directory).context("Create frontend config directory")?;
    let mut temp =
        tempfile::NamedTempFile::new_in(directory).context("Create temporary frontend config")?;
    temp.write_all(patched.as_bytes())
        .context("Write editor preference")?;
    temp.persist(path).context("Save editor preference")?;
    Ok(validated.file_opener)
}

//! Downloads NVIDIA's runtime for the user and unpacks it (D-020).
//!
//! Windows' own `curl.exe` and `tar.exe` do the transfer and the unzipping, as the update
//! check does, so the app needs no network or zip library of its own. The download arrives
//! through a pipe: if PortaCap stops, curl loses its reader and stops too. A download that
//! was interrupted carries on where it left off. Nothing is unpacked until the whole file has
//! the fingerprint that [`RuntimePackage`] names.

use std::ffi::OsString;
use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::Duration;

use sha2::{Digest, Sha256};

use crate::{InstallError, InstallProgress, InstallStep, RuntimePackage, missing_libraries};

/// Windows process creation flag: run a console program without opening a console window.
/// <https://learn.microsoft.com/windows/win32/procthread/process-creation-flags>
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// How much is moved at a time.
const CHUNK_BYTES: usize = 256 * 1024;
/// How often a running unpack is checked on.
const CHECK_INTERVAL: Duration = Duration::from_millis(100);
/// curl's exit code when the server will not carry on from the middle of a file.
const CURL_CANNOT_RESUME: i32 = 33;

fn file_error(path: &Path) -> impl FnOnce(io::Error) -> InstallError + '_ {
    move |error| InstallError::File { path: path.to_path_buf(), reason: error.to_string() }
}

/// Where `package`'s libraries are under `root`, if they are all there.
pub fn installed_library_folder(root: &Path, package: &RuntimePackage) -> Option<PathBuf> {
    let folder = library_folder(&root.join(package.version), package);
    missing_libraries(&folder).is_empty().then_some(folder)
}

fn library_folder(version_folder: &Path, package: &RuntimePackage) -> PathBuf {
    package.library_path.split('/').fold(version_folder.to_path_buf(), |path, part| path.join(part))
}

/// Downloads `package` into `root`, checks it, unpacks it into a folder named after its
/// version and returns the folder holding the libraries. Blocks for as long as that takes:
/// call it on a thread of its own.
///
/// # Errors
/// Returns why it stopped. A partial download stays for the next attempt.
pub fn install_runtime(
    package: &RuntimePackage,
    root: &Path,
    progress: &InstallProgress,
) -> Result<PathBuf, InstallError> {
    if let Some(folder) = installed_library_folder(root, package) {
        return Ok(folder);
    }
    fs::create_dir_all(root).map_err(file_error(root))?;
    let download = root.join(format!("{}.part", package.file_name));
    progress.enter(InstallStep::Downloading);
    fetch(package, &download, progress)?;
    progress.enter(InstallStep::Checking);
    check_fingerprint(package, &download, progress)?;
    progress.enter(InstallStep::Unpacking);
    let folder = unpack(package, root, &download, progress)?;
    // Only wasted space if it stays behind.
    let _ = fs::remove_file(&download);
    Ok(folder)
}

/// Downloads the rest of the file into `download`.
fn fetch(
    package: &RuntimePackage,
    download: &Path,
    progress: &InstallProgress,
) -> Result<(), InstallError> {
    let mut length = fs::metadata(download).map_or(0, |metadata| metadata.len());
    if length > package.download_bytes {
        fs::remove_file(download).map_err(file_error(download))?;
        length = 0;
    }
    progress.set_downloaded_bytes(length);
    if length == package.download_bytes {
        return Ok(());
    }
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(download)
        .map_err(file_error(download))?;
    let mut child = start_curl(package, length)?;
    let copied = copy_download(&mut child, &mut file, download, progress);
    if copied.is_err() {
        let _ = child.kill();
    }
    let output = child.wait_with_output().map_err(|error| download_error(error.to_string()))?;
    copied?;
    // Cancel may be pressed while nothing is arriving, and curl then give up by itself: that
    // is still the user stopping it, not a failure.
    progress.check_cancelled()?;
    if output.status.success() {
        return Ok(());
    }
    if output.status.code() == Some(CURL_CANNOT_RESUME) {
        drop(file);
        fs::remove_file(download).map_err(file_error(download))?;
    }
    Err(download_error(String::from_utf8_lossy(&output.stderr).trim().to_string()))
}

fn download_error(reason: String) -> InstallError {
    InstallError::Download(reason)
}

fn start_curl(package: &RuntimePackage, offset: u64) -> Result<Child, InstallError> {
    system_command("curl.exe")
        .args(["--fail", "--location", "--silent", "--show-error"])
        // Give up on a server that does not answer, or a transfer that has all but stopped.
        .args(["--connect-timeout", "30", "--speed-limit", "1000", "--speed-time", "60"])
        .args(["--continue-at", &offset.to_string()])
        .args(["--user-agent", concat!("PortaCap/", env!("CARGO_PKG_VERSION"))])
        .arg(package.address)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| download_error(format!("could not run curl: {error}")))
}

/// Moves what curl sends into the file, counting it.
fn copy_download(
    child: &mut Child,
    file: &mut File,
    download: &Path,
    progress: &InstallProgress,
) -> Result<(), InstallError> {
    let Some(mut source) = child.stdout.take() else {
        return Err(download_error("curl gave no output".to_string()));
    };
    let mut chunk = vec![0; CHUNK_BYTES];
    loop {
        progress.check_cancelled()?;
        let length = source.read(&mut chunk).map_err(|error| download_error(error.to_string()))?;
        if length == 0 {
            return Ok(());
        }
        file.write_all(&chunk[..length]).map_err(file_error(download))?;
        progress.add_downloaded_bytes(length as u64);
    }
}

/// Deletes the file and fails unless its SHA-256 is the package's.
fn check_fingerprint(
    package: &RuntimePackage,
    download: &Path,
    progress: &InstallProgress,
) -> Result<(), InstallError> {
    let mut file = File::open(download).map_err(file_error(download))?;
    let mut hasher = Sha256::new();
    let mut chunk = vec![0; CHUNK_BYTES];
    loop {
        progress.check_cancelled()?;
        let length = file.read(&mut chunk).map_err(file_error(download))?;
        if length == 0 {
            break;
        }
        hasher.update(&chunk[..length]);
    }
    drop(file);
    if hexadecimal(&hasher.finalize()) == package.sha256 {
        return Ok(());
    }
    fs::remove_file(download).map_err(file_error(download))?;
    Err(InstallError::WrongContent)
}

/// Bytes as lower-case hexadecimal.
fn hexadecimal(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut text, byte| {
        // Writing into a string cannot fail.
        let _ = write!(text, "{byte:02x}");
        text
    })
}

/// Unzips the libraries and licence texts beside their final folder, then moves them there,
/// so that a half-unpacked folder never counts as installed.
fn unpack(
    package: &RuntimePackage,
    root: &Path,
    download: &Path,
    progress: &InstallProgress,
) -> Result<PathBuf, InstallError> {
    let staging = root.join(format!("{}.unpacking", package.version));
    let finished = root.join(package.version);
    remove_folder(&staging)?;
    fs::create_dir_all(&staging).map_err(file_error(&staging))?;
    let unpacked = run_tar(package, &staging, download, progress);
    if unpacked.is_err() {
        let _ = fs::remove_dir_all(&staging);
    }
    unpacked?;
    let missing = missing_libraries(&library_folder(&staging, package));
    if !missing.is_empty() {
        let _ = fs::remove_dir_all(&staging);
        return Err(InstallError::Unpack(format!("it has no {}", missing.join(", "))));
    }
    remove_folder(&finished)?;
    fs::rename(&staging, &finished).map_err(file_error(&finished))?;
    Ok(library_folder(&finished, package))
}

fn remove_folder(folder: &Path) -> Result<(), InstallError> {
    match fs::remove_dir_all(folder) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(file_error(folder)(error)),
        _ => Ok(()),
    }
}

/// Windows' tar reads zip files too.
fn run_tar(
    package: &RuntimePackage,
    staging: &Path,
    download: &Path,
    progress: &InstallProgress,
) -> Result<(), InstallError> {
    let mut child = system_command("tar.exe")
        .arg("-xf")
        .arg(download)
        .arg("-C")
        .arg(staging)
        .args([package.library_path, package.licence_path])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| InstallError::Unpack(format!("could not run tar: {error}")))?;
    while matches!(child.try_wait(), Ok(None)) {
        if progress.is_cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(InstallError::Cancelled);
        }
        thread::sleep(CHECK_INTERVAL);
    }
    let output =
        child.wait_with_output().map_err(|error| InstallError::Unpack(error.to_string()))?;
    if output.status.success() {
        return Ok(());
    }
    Err(InstallError::Unpack(String::from_utf8_lossy(&output.stderr).trim().to_string()))
}

/// One of Windows' own programs, by full path so nothing else on `PATH` can stand in for it.
fn system_command(name: &str) -> Command {
    let mut command = Command::new(system_program(std::env::var_os("SystemRoot"), name));
    // A release build has no console, so Windows would open a new window for the program.
    command.creation_flags(CREATE_NO_WINDOW);
    command
}

/// `System32\<name>` under the Windows folder named by `%SystemRoot%`, or under the usual
/// `C:\Windows` if that is missing or not a full path.
fn system_program(system_root: Option<OsString>, name: &str) -> PathBuf {
    system_root
        .map(PathBuf::from)
        .filter(|root| root.is_absolute())
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
        .join("System32")
        .join(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::RUNTIME_LIBRARIES;

    /// A folder for one test, empty at the start and removed at the end.
    struct TestFolder(PathBuf);

    impl TestFolder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir()
                .join(format!("portacap-install-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).expect("temporary folder");
            Self(path)
        }
    }

    impl Drop for TestFolder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn leak(text: String) -> &'static str {
        Box::leak(text.into_boxed_str())
    }

    /// A small stand-in for NVIDIA's file, served from this computer's disk.
    fn stand_in(folder: &Path, libraries: &[&str]) -> RuntimePackage {
        let source = folder.join("source");
        let library_folder = source.join("nvvfx").join("libs");
        let licence_folder = source.join("licences");
        fs::create_dir_all(&library_folder).expect("library folder");
        fs::create_dir_all(&licence_folder).expect("licence folder");
        for name in libraries {
            fs::write(library_folder.join(name), name.repeat(1000)).expect("library");
        }
        fs::write(licence_folder.join("LICENSE.txt"), "terms").expect("licence");
        fs::write(source.join("not-wanted.txt"), "left in the file").expect("extra file");
        let archive = folder.join("package.zip");
        let status = system_command("tar.exe")
            .args(["--format", "zip", "-cf"])
            .arg(&archive)
            .arg("-C")
            .arg(&source)
            .args(["nvvfx", "licences", "not-wanted.txt"])
            .status()
            .expect("tar runs");
        assert!(status.success());
        let bytes = fs::read(&archive).expect("archive");
        let fingerprint = hexadecimal(&Sha256::digest(&bytes));
        let address = format!("file:///{}", archive.display().to_string().replace('\\', "/"));
        RuntimePackage {
            version: "1.0",
            file_name: "package.zip",
            address: leak(address),
            sha256: leak(fingerprint),
            download_bytes: bytes.len() as u64,
            installed_bytes: 0,
            library_path: "nvvfx/libs",
            licence_path: "licences",
        }
    }

    #[test]
    fn a_package_is_fetched_checked_and_unpacked() {
        let folder = TestFolder::new("whole");
        let package = stand_in(&folder.0, &RUNTIME_LIBRARIES);
        let root = folder.0.join("installed here");
        assert_eq!(installed_library_folder(&root, &package), None);
        let progress = InstallProgress::default();
        let libraries = install_runtime(&package, &root, &progress).expect("installed");
        assert_eq!(libraries, root.join("1.0").join("nvvfx").join("libs"));
        assert_eq!(installed_library_folder(&root, &package), Some(libraries));
        assert!(root.join("1.0").join("licences").join("LICENSE.txt").is_file());
        assert!(!root.join("1.0").join("not-wanted.txt").exists());
        assert!(!root.join("package.zip.part").exists());
        assert!(!root.join("1.0.unpacking").exists());
        assert_eq!(progress.downloaded_bytes(), package.download_bytes);
        assert_eq!(progress.step(), InstallStep::Unpacking);
    }

    #[test]
    fn an_interrupted_download_carries_on() {
        let folder = TestFolder::new("resume");
        let package = stand_in(&folder.0, &RUNTIME_LIBRARIES);
        let bytes = fs::read(folder.0.join("package.zip")).expect("archive");
        let root = folder.0.join("root");
        fs::create_dir_all(&root).expect("root");
        fs::write(root.join("package.zip.part"), &bytes[..bytes.len() / 2]).expect("partial");
        install_runtime(&package, &root, &InstallProgress::default()).expect("installed");
    }

    #[test]
    fn a_file_with_another_fingerprint_is_deleted() {
        let folder = TestFolder::new("wrong");
        let mut package = stand_in(&folder.0, &RUNTIME_LIBRARIES);
        package.sha256 = "0000000000000000000000000000000000000000000000000000000000000000";
        let root = folder.0.join("root");
        let result = install_runtime(&package, &root, &InstallProgress::default());
        assert_eq!(result, Err(InstallError::WrongContent));
        assert!(!root.join("package.zip.part").exists());
        assert!(!root.join("1.0").exists());
    }

    #[test]
    fn a_package_without_the_libraries_is_not_installed() {
        let folder = TestFolder::new("short");
        let package = stand_in(&folder.0, &RUNTIME_LIBRARIES[..1]);
        let root = folder.0.join("root");
        let result = install_runtime(&package, &root, &InstallProgress::default());
        let Err(InstallError::Unpack(reason)) = result else { panic!("{result:?}") };
        assert!(reason.contains("NVVideoEffects.dll"), "{reason}");
        assert!(!root.join("1.0").exists());
    }

    #[test]
    fn a_cancelled_installation_stops() {
        let folder = TestFolder::new("cancel");
        let package = stand_in(&folder.0, &RUNTIME_LIBRARIES);
        let progress = InstallProgress::default();
        progress.cancel();
        let result = install_runtime(&package, &folder.0.join("root"), &progress);
        assert_eq!(result, Err(InstallError::Cancelled));
    }

    #[test]
    fn a_missing_file_explains_itself() {
        let folder = TestFolder::new("gone");
        let package = stand_in(&folder.0, &RUNTIME_LIBRARIES);
        fs::remove_file(folder.0.join("package.zip")).expect("removed");
        let result = install_runtime(&package, &folder.0.join("root"), &InstallProgress::default());
        let Err(InstallError::Download(reason)) = result else { panic!("{result:?}") };
        assert!(reason.contains("curl"), "{reason}");
    }

    #[test]
    fn system_programs_are_found_under_the_system_root() {
        let path = system_program(Some(r"D:\Windows".into()), "tar.exe");
        assert_eq!(path, PathBuf::from(r"D:\Windows\System32\tar.exe"));
        let fallback = PathBuf::from(r"C:\Windows\System32\tar.exe");
        assert_eq!(system_program(None, "tar.exe"), fallback);
        assert_eq!(system_program(Some("relative".into()), "tar.exe"), fallback);
    }

    /// The real NVIDIA file, already on this computer, through the same steps.
    #[test]
    #[ignore = "needs NVIDIA's file on disk"]
    fn the_real_file_installs_from_disk() {
        let source = std::env::var("PORTACAP_NVIDIA_PACKAGE").expect("path of the file");
        let root = std::env::var_os("PORTACAP_NVIDIA_ROOT").map(PathBuf::from).expect("target");
        let package = RuntimePackage {
            address: leak(format!("file:///{}", source.replace('\\', "/"))),
            ..crate::RUNTIME_PACKAGE
        };
        let libraries =
            install_runtime(&package, &root, &InstallProgress::default()).expect("installed");
        println!("{}", libraries.display());
    }
}

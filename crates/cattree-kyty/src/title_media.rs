// SPDX-License-Identifier: GPL-3.0-or-later
// Read-only title assets for the selected game. Media is never written to disk.
use image::{ImageReader, RgbaImage};
use std::{
    fs,
    io::{self, Cursor, Read, Write},
    os::{fd::AsRawFd, unix::process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

#[cfg(feature = "native-atrac9")]
#[path = "title_media_atrac9.rs"]
mod native_atrac9;

const MAX_IMAGE: usize = 16 * 1024 * 1024;
const MAX_AUDIO: usize = 32 * 1024 * 1024;
const PREVIEW_SECONDS: usize = 45;
pub const PCM_HZ: i32 = 48_000;
pub const PCM_CHANNELS: i32 = 2;

pub enum Update {
    Art(RgbaImage),
    Music(Vec<u8>),
}

pub struct Job {
    pub updates: Receiver<Update>,
    cancelled: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Job {
    /// Stop publishing title media without waiting for local I/O or decoding.
    /// The worker still owns and reaps any decoder child during cancellation.
    pub fn cancel_async(mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
        drop(self.thread.take());
    }

    pub fn start(game: PathBuf, emulator: PathBuf, music: bool) -> Self {
        let cancelled = Arc::new(AtomicBool::new(false));
        let stop = cancelled.clone();
        let (tx, updates) = mpsc::channel();
        let thread = thread::spawn(move || {
            if let Some(art) = artwork(&game, &emulator, &stop)
                && tx.send(Update::Art(art)).is_err()
            {
                return;
            }
            if music
                && !stop.load(Ordering::Relaxed)
                && let Some(pcm) = music_pcm(&game, &emulator, &stop)
            {
                let _ = tx.send(Update::Music(pcm));
            }
        });
        Self {
            updates,
            cancelled,
            thread: Some(thread),
        }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
        if let Some(worker) = self.thread.take() {
            let _ = worker.join();
        }
    }
}

fn nonblocking(pipe: &impl AsRawFd) -> io::Result<()> {
    let fd = pipe.as_raw_fd();
    // The descriptor is owned by the caller and remains live for both calls.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn capture(
    mut command: Command,
    input: Option<Vec<u8>>,
    limit: usize,
    stop: &AtomicBool,
) -> Option<Vec<u8>> {
    if stop.load(Ordering::Relaxed) {
        return None;
    }
    let mut child = command
        .process_group(0)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .spawn()
        .ok()?;
    let result = (|| {
        let mut stdout = child.stdout.take();
        let mut stdin = child.stdin.take();
        nonblocking(stdout.as_ref()?).ok()?;
        if let Some(pipe) = &stdin {
            nonblocking(pipe).ok()?;
        }
        let mut input = input.as_deref().unwrap_or_default();
        let mut out = Vec::new();
        let mut chunk = [0; 16 * 1024];
        let start = Instant::now();
        while !stop.load(Ordering::Relaxed) && start.elapsed() < Duration::from_secs(4) {
            let mut moved = false;
            if let Some(pipe) = &mut stdin {
                match pipe.write(input) {
                    Ok(n) => {
                        input = &input[n..];
                        moved = n > 0;
                        if input.is_empty() || n == 0 {
                            stdin = None;
                        }
                    }
                    Err(e)
                        if matches!(
                            e.kind(),
                            io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
                        ) => {}
                    Err(e) if e.kind() == io::ErrorKind::BrokenPipe => {
                        stdin = None;
                    }
                    Err(_) => return None,
                }
            }
            if let Some(pipe) = &mut stdout {
                match pipe.read(&mut chunk) {
                    Ok(0) => stdout = None,
                    Ok(n) if n <= limit.saturating_sub(out.len()) => {
                        out.extend_from_slice(&chunk[..n]);
                        moved = true;
                    }
                    Ok(_) => return None,
                    Err(e)
                        if matches!(
                            e.kind(),
                            io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
                        ) => {}
                    Err(_) => return None,
                }
            }
            if stdout.is_none()
                && let Some(status) = child.try_wait().ok()?
            {
                return status.success().then_some(out);
            }
            if !moved {
                thread::sleep(Duration::from_millis(5));
            }
        }
        None
    })();
    if result.is_none() {
        // Reap the helper and kill any ordinary wrapper children still holding the pipes.
        // Nonblocking I/O also guarantees a detached descendant cannot stall cancellation.
        unsafe {
            libc::kill(-(child.id() as libc::pid_t), libc::SIGKILL);
        }
        let _ = child.wait();
    }
    result
}

fn read_file(path: &Path, max: usize) -> Option<Vec<u8>> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > max as u64 {
        return None;
    }
    let mut data = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(max as u64 + 1)
        .read_to_end(&mut data)
        .ok()?;
    (data.len() <= max).then_some(data)
}

pub(crate) fn asset(
    game: &Path,
    emulator: &Path,
    file: &str,
    max: usize,
    stop: &AtomicBool,
) -> Option<Vec<u8>> {
    if stop.load(Ordering::Relaxed) {
        return None;
    }
    if game.is_dir() {
        return read_file(&game.join(file), max);
    }
    if !emulator.is_file() {
        return None;
    }
    let mut cmd = Command::new(emulator);
    cmd.arg("--zar-cat").arg(game).arg(file);
    // The installed emulator's archive reader is shared by the stock launcher and packaging.
    capture(cmd, None, max, stop)
}

fn decode_image(bytes: &[u8]) -> Option<RgbaImage> {
    let mut decoder = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(64 * 1024 * 1024);
    decoder.limits(limits);
    Some(decoder.decode().ok()?.into_rgba8())
}

fn decode_dds(bytes: &[u8]) -> Option<RgbaImage> {
    let dds = image_dds::ddsfile::Dds::read(Cursor::new(bytes)).ok()?;
    if !(1..=4096).contains(&dds.get_width())
        || !(1..=4096).contains(&dds.get_height())
        || dds.get_depth() > 1
        || dds.get_num_array_layers() > 1
    {
        return None;
    }
    image_dds::image_from_dds(&dds, 0).ok()
}

fn thumbnail(frame: RgbaImage, (w, h): (u32, u32)) -> RgbaImage {
    if frame.width() > w || frame.height() > h {
        image::DynamicImage::ImageRgba8(frame)
            .thumbnail(w, h)
            .into_rgba8()
    } else {
        frame
    }
}

pub fn cover_file(path: &Path) -> Option<RgbaImage> {
    let bytes = read_file(path, MAX_IMAGE)?;
    Some(thumbnail(decode_image(&bytes)?, (320, 320)))
}

fn picture(
    game: &Path,
    emulator: &Path,
    names: &[&str],
    size: (u32, u32),
    stop: &AtomicBool,
) -> Option<RgbaImage> {
    names.iter().find_map(|name| {
        let data = asset(game, emulator, name, MAX_IMAGE, stop)?;
        let frame = if name.ends_with(".dds") {
            decode_dds(&data)?
        } else {
            decode_image(&data)?
        };
        Some(thumbnail(frame, size))
    })
}

pub fn artwork(game: &Path, emulator: &Path, stop: &AtomicBool) -> Option<RgbaImage> {
    picture(
        game,
        emulator,
        &[
            "sce_sys/pic0.png",
            "sce_sys/pic0.dds",
            "sce_sys/pic1.png",
            "sce_sys/pic1.dds",
        ],
        (1280, 720),
        stop,
    )
}

pub fn cover(game: &Path, emulator: &Path, stop: &AtomicBool) -> Option<RgbaImage> {
    picture(
        game,
        emulator,
        &["sce_sys/icon0.png", "sce_sys/icon0.dds"],
        (320, 320),
        stop,
    )
}

fn music_pcm(game: &Path, emulator: &Path, stop: &AtomicBool) -> Option<Vec<u8>> {
    let data = asset(game, emulator, "sce_sys/snd0.at9", MAX_AUDIO, stop)?;
    #[cfg(feature = "native-atrac9")]
    if let Some(pcm) = native_atrac9::decode(&data, stop) {
        return Some(pcm);
    }
    ffmpeg_pcm(data, stop)
}

fn ffmpeg_pcm(data: Vec<u8>, stop: &AtomicBool) -> Option<Vec<u8>> {
    let mut ffmpeg = Command::new("ffmpeg");
    ffmpeg
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-nostdin",
            "-protocol_whitelist",
            "pipe",
            "-f",
            "wav",
            "-threads",
            "1",
            "-i",
            "pipe:0",
            "-t",
        ])
        .arg(PREVIEW_SECONDS.to_string())
        .args(["-map", "0:a:0", "-vn", "-ac"])
        .arg(PCM_CHANNELS.to_string())
        .arg("-ar")
        .arg(PCM_HZ.to_string())
        .args(["-f", "s16le", "pipe:1"]);
    let pcm = capture(
        ffmpeg,
        Some(data),
        PREVIEW_SECONDS * PCM_HZ as usize * PCM_CHANNELS as usize * 2,
        stop,
    )?;
    (!pcm.is_empty() && pcm.len() % 4 == 0).then_some(pcm)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancellation_terminates_decoder() {
        let flag = AtomicBool::new(false);
        let mut child = Command::new("sleep");
        child.arg("30");
        thread::scope(|scope| {
            scope.spawn(|| {
                thread::sleep(Duration::from_millis(35));
                flag.store(true, Ordering::Relaxed);
            });
            let started = Instant::now();
            assert!(capture(child, None, 1024, &flag).is_none());
            assert!(started.elapsed() < Duration::from_secs(2));
        });
    }

    #[test]
    fn cancellation_does_not_wait_for_an_inherited_pipe() {
        let stop = AtomicBool::new(false);
        let mut wrapper = Command::new("/bin/sh");
        wrapper.args(["-c", "sleep 30 & exit 0"]);
        thread::scope(|scope| {
            scope.spawn(|| {
                thread::sleep(Duration::from_millis(60));
                stop.store(true, Ordering::Relaxed);
            });
            let start = Instant::now();
            assert!(capture(wrapper, None, 1024, &stop).is_none());
            assert!(start.elapsed() < Duration::from_secs(2));
        });
    }

    #[test]
    fn optional_atrac_sample() {
        let Some(sample) = std::env::var_os("CATTREE_MEDIA_TEST_SAMPLE") else {
            return;
        };
        let dir = std::env::temp_dir().join(format!("cattree-at9-test-{}", std::process::id()));
        fs::create_dir_all(dir.join("sce_sys")).unwrap();
        fs::copy(sample, dir.join("sce_sys/snd0.at9")).unwrap();
        let job = Job::start(dir.clone(), PathBuf::from("/does/not/exist"), true);
        let Update::Music(pcm) = job.updates.recv_timeout(Duration::from_secs(5)).unwrap() else {
            panic!("expected a music preview");
        };
        assert!(pcm.len() > 1024 && pcm.len() % 4 == 0);
        assert!(pcm.iter().any(|&byte| byte != 0));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn optional_dds_sample() {
        let Some(sample) = std::env::var_os("CATTREE_MEDIA_TEST_DDS") else {
            return;
        };
        let dir = std::env::temp_dir().join(format!("cattree-dds-test-{}", std::process::id()));
        fs::create_dir_all(dir.join("sce_sys")).unwrap();
        fs::copy(sample, dir.join("sce_sys/pic0.dds")).unwrap();
        let art = artwork(&dir, Path::new("/does/not/exist"), &AtomicBool::new(false)).unwrap();
        assert!(art.width() <= 1280 && art.height() <= 720);
        assert!(art.pixels().any(|p| p.0[0] > 0 || p.0[1] > 0 || p.0[2] > 0));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn embedded_cover_uses_dds_when_png_is_unreadable() {
        use image_dds::ddsfile::{
            AlphaMode, D3D10ResourceDimension, Dds, DxgiFormat, NewDxgiParams,
        };

        let dir = std::env::temp_dir().join(format!("cattree-dds-cover-{}", std::process::id()));
        let assets = dir.join("sce_sys");
        fs::create_dir_all(&assets).unwrap();
        fs::write(assets.join("icon0.png"), b"not an image").unwrap();
        let rgba = [7, 87, 147, 255];
        let mut dds = Dds::new_dxgi(NewDxgiParams {
            height: 2,
            width: 2,
            depth: None,
            format: DxgiFormat::R8G8B8A8_UNorm,
            mipmap_levels: None,
            array_layers: None,
            caps2: None,
            is_cubemap: false,
            resource_dimension: D3D10ResourceDimension::Texture2D,
            alpha_mode: AlphaMode::Straight,
        })
        .unwrap();
        dds.data = rgba.repeat(4);
        dds.write(&mut fs::File::create(assets.join("icon0.dds")).unwrap())
            .unwrap();
        let stop = AtomicBool::new(false);
        let image = cover(&dir, Path::new("/does/not/exist"), &stop).unwrap();
        assert_eq!(image.dimensions(), (2, 2));
        assert_eq!(image.get_pixel(0, 0).0, rgba);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reads_pic0_and_falls_back_to_pic1() {
        let dir = std::env::temp_dir().join(format!("cattree-title-art-{}", std::process::id()));
        fs::create_dir_all(dir.join("sce_sys")).unwrap();
        let first = dir.join("sce_sys/pic0.png");
        let second = dir.join("sce_sys/pic1.png");
        image::RgbaImage::from_pixel(8, 5, image::Rgba([20, 40, 60, 255]))
            .save(&first)
            .unwrap();
        image::RgbaImage::from_pixel(4, 6, image::Rgba([80, 100, 160, 255]))
            .save(second)
            .unwrap();
        let cancelled = AtomicBool::new(false);
        let emulator = Path::new("/does/not/exist");
        assert_eq!(
            artwork(&dir, emulator, &cancelled).unwrap().dimensions(),
            (8, 5)
        );
        fs::write(first, b"invalid PNG").unwrap();
        assert_eq!(
            artwork(&dir, emulator, &cancelled).unwrap().dimensions(),
            (4, 6)
        );
        cancelled.store(true, Ordering::Relaxed);
        assert!(artwork(&dir, emulator, &cancelled).is_none());
        fs::remove_dir_all(dir).unwrap();
    }
}

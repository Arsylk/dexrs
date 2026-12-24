//! The part of the device's file system no app owns: `/proc`, `/sys`, `/dev`, `/system` and the
//! other read-only partitions, as an untrusted app on Android 14 sees them.
//!
//! With a native bridge the emulated process answers for these paths
//! ([`JniBridgeHost::env_stat`](crate::JniBridgeHost::env_stat) and its siblings), so that Java and
//! native code read the same bytes. [`ProcessView`] answers when there is none.
//!
//! What an app may read follows AOSP's `system/sepolicy` (android14-release): `untrusted_app` has
//! no access to `proc_version`, `proc_uptime`, `proc_loadavg`, `proc_stat`, `proc_net` or the
//! generic `proc` label (`private/app_neverallows.te`), and may not list `/`, `/dev`, `/apex` and
//! generic `/sys` directories (`public/domain.te`).

use std::fmt::Write as _;

use crate::app_install::AppInstallPaths;
use crate::policy::DeviceProfile;

/// `S_IFMT`: the file type bits of [`FileStat::mode`].
pub const S_IFMT: u32 = 0o170_000;
/// The type of a directory in [`FileStat::mode`].
pub const S_IFDIR: u32 = 0o040_000;
/// The type of a regular file.
pub const S_IFREG: u32 = 0o100_000;
/// The type of a symbolic link.
pub const S_IFLNK: u32 = 0o120_000;
/// The type of a character device.
pub const S_IFCHR: u32 = 0o020_000;

/// A Linux error number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Errno(pub i32);

impl Errno {
    /// No such file or directory.
    pub const ENOENT: Self = Self(2);
    /// Bad file descriptor.
    pub const EBADF: Self = Self(9);
    /// Permission denied.
    pub const EACCES: Self = Self(13);
    /// File exists.
    pub const EEXIST: Self = Self(17);
    /// Not a directory.
    pub const ENOTDIR: Self = Self(20);
    /// Is a directory.
    pub const EISDIR: Self = Self(21);
    /// Invalid argument.
    pub const EINVAL: Self = Self(22);
    /// Read-only file system.
    pub const EROFS: Self = Self(30);
    /// Too many symbolic links encountered.
    pub const ELOOP: Self = Self(40);

    /// The constant's name and bionic's `strerror` text.
    #[must_use]
    pub const fn describe(self) -> Option<(&'static str, &'static str)> {
        Some(match self.0 {
            1 => ("EPERM", "Operation not permitted"),
            2 => ("ENOENT", "No such file or directory"),
            3 => ("ESRCH", "No such process"),
            5 => ("EIO", "I/O error"),
            6 => ("ENXIO", "No such device or address"),
            9 => ("EBADF", "Bad file descriptor"),
            13 => ("EACCES", "Permission denied"),
            16 => ("EBUSY", "Device or resource busy"),
            17 => ("EEXIST", "File exists"),
            19 => ("ENODEV", "No such device"),
            20 => ("ENOTDIR", "Not a directory"),
            21 => ("EISDIR", "Is a directory"),
            22 => ("EINVAL", "Invalid argument"),
            30 => ("EROFS", "Read-only file system"),
            36 => ("ENAMETOOLONG", "File name too long"),
            39 => ("ENOTEMPTY", "Directory not empty"),
            40 => ("ELOOP", "Too many symbolic links encountered"),
            _ => return None,
        })
    }

    /// `strerror(3)`.
    #[must_use]
    pub fn text(self) -> String {
        self.describe().map_or_else(
            || format!("Unknown error {}", self.0),
            |(_, t)| t.to_owned(),
        )
    }

    /// `ErrnoException.getMessage()` of a failed call of `function`.
    #[must_use]
    pub fn message(self, function: &str) -> String {
        let name = self
            .describe()
            .map_or_else(|| format!("errno {}", self.0), |(name, _)| name.to_owned());
        format!("{function} failed: {name} ({})", self.text())
    }
}

/// What `stat(2)` says about a file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileStat {
    /// Type and permission bits.
    pub mode: u32,
    /// Owner.
    pub uid: u32,
    /// Group.
    pub gid: u32,
    /// Length in bytes.
    pub size: u64,
    /// Inode number.
    pub ino: u64,
    /// Device, as `makedev(3)` packs it.
    pub dev: u64,
    /// Modification time in seconds since 1970.
    pub mtime: i64,
    /// Target, for a symbolic link.
    pub link: Option<String>,
}

impl FileStat {
    /// Whether this is a directory.
    #[must_use]
    pub const fn is_dir(&self) -> bool {
        self.mode & S_IFMT == S_IFDIR
    }

    /// Whether this is a regular file.
    #[must_use]
    pub const fn is_file(&self) -> bool {
        self.mode & S_IFMT == S_IFREG
    }

    /// Whether a process of `uid` (its own group and no other) gets every permission bit of
    /// `want` (`rwx`).
    #[must_use]
    pub const fn allows(&self, uid: u32, want: u32) -> bool {
        let shift = if self.uid == uid {
            6
        } else if self.gid == uid {
            3
        } else {
            0
        };
        (self.mode >> shift) & want == want
    }
}

/// Whether `path` (normalized) lies outside the storage apps write to, so that the system decides
/// what is there: every partition but `/data` and shared storage.
#[must_use]
pub fn is_env_path(path: &str) -> bool {
    let first = path.trim_start_matches('/').split('/').next();
    // `/tmp` and `/assets` are directories of the sandbox itself.
    !matches!(
        first,
        Some("data" | "sdcard" | "storage" | "mnt" | "tmp" | "assets")
    )
}

/// The device and inode numbers of the file at `path`, the same ones runidbg derives.
#[must_use]
pub fn file_identity(path: &str) -> (u64, u64) {
    let (major, minor) = device_of(path);
    let hash = path.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    ((major << 8) | minor, hash % 90_000_000 + 1_000_000)
}

fn device_of(path: &str) -> (u64, u64) {
    if ["/system", "/apex", "/vendor", "/product"]
        .iter()
        .any(|p| path.starts_with(p))
    {
        (0xfd, 0x00)
    } else if path.starts_with("/data") {
        (0xfd, 0x05)
    } else {
        (0xfd, 0x0b)
    }
}

/// The numbers a process has. Its main thread's id is `pid`, its group is `uid`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProcessIdentity {
    /// Process id.
    pub pid: u32,
    /// Process id of the zygote.
    pub ppid: u32,
    /// App id, `u0_a<uid - 10000>`.
    pub uid: u32,
}

/// The emulated app process.
pub const APP_PROCESS: ProcessIdentity = ProcessIdentity {
    pid: 10_420,
    ppid: 1000,
    uid: 10_123,
};

/// `/proc/sys/kernel/random/boot_id`, runidbg's default.
const BOOT_ID: &str = "7c1f5a52-8c0e-4e0b-9b1d-2f6a90d3c845";

/// What the kernel of a device says about its hardware.
struct Hardware {
    /// `MIDR_EL1` and highest frequency in kHz of each core.
    cores: [(u32, u32); 9],
    count: usize,
    ram_kb: u64,
}

fn hardware(device: DeviceProfile) -> Hardware {
    // Tensor G3, as runidbg's `cpu_spec.rs` has it for every device.
    const LITTLE: (u32, u32) = (0x411f_d461, 1_704_000);
    const MID: (u32, u32) = (0x411f_d4d0, 2_367_000);
    const BIG: (u32, u32) = (0x411f_d4e0, 2_914_000);
    let (count, ram_gib) = match device {
        DeviceProfile::Pixel8Pro => (9, 12),
        DeviceProfile::Pixel5 => (8, 8),
        DeviceProfile::S24Ultra => (8, 12),
        DeviceProfile::Xiaomi14 => (8, 16),
    };
    Hardware {
        cores: [LITTLE, LITTLE, LITTLE, LITTLE, MID, MID, MID, MID, BIG],
        count,
        ram_kb: ram_gib * 1024 * 1024,
    }
}

/// The threads ART starts in every app process, in order, after the main thread. The names of
/// binder threads also hold the process id.
const RUNTIME_THREADS: &[&str] = &[
    "Signal Catcher",
    "perfetto_hprof_",
    "ADB-JDWP Connec",
    "Jit thread pool",
    "HeapTaskDaemon",
    "ReferenceQueueD",
    "FinalizerDaemon",
    "FinalizerWatchd",
    "binder:_1",
    "binder:_2",
    "Profile Saver",
];

/// What an app gets at a path.
enum Node {
    /// Its bytes.
    Text(Vec<u8>),
    /// A directory, and its entries where an app may list it.
    Dir(Vec<String>),
    /// A symbolic link.
    Link(String),
    /// It is there, and the app may neither open nor `stat` it.
    Denied,
    /// A directory an app can pass through and `stat`, but not list.
    Closed,
    /// A file of a system image, whose bytes are not here.
    Image(SystemFile),
    /// A character device.
    Device,
}

/// Why [`ProcessView::read`] has no bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadError {
    /// The error `open(2)` or `read(2)` gives.
    Errno(Errno),
    /// The file is there and readable, but its bytes are not known here.
    Unknown,
}

/// A file of the system image: path, length, permission bits, group.
#[derive(Clone, Copy)]
struct SystemFile(&'static str, u64, u32, u32);

const ART: &str = "/apex/com.android.art/lib64/libart.so";
const LIBC: &str = "/apex/com.android.runtime/lib64/bionic/libc.so";
const LINKER: &str = "/apex/com.android.runtime/bin/linker64";
const APP_PROCESS64: &str = "/system/bin/app_process64";
const BOOT_OAT: &str = "/data/misc/apexdata/com.android.art/dalvik-cache/arm64/boot.oat";

/// The system files an app process maps, plus others apps look for.
const SYSTEM_FILES: &[SystemFile] = &[
    SystemFile("/system/build.prop", 5636, 0o600, 0),
    SystemFile("/system/bin/sh", 334_944, 0o755, 2000),
    SystemFile("/system/bin/toybox", 551_360, 0o755, 2000),
    SystemFile(APP_PROCESS64, 51_856, 0o755, 2000),
    SystemFile("/system/framework/framework.jar", 49_754_670, 0o644, 0),
    SystemFile("/system/fonts/Roboto-Regular.ttf", 2_371_712, 0o644, 0),
    SystemFile("/system/lib64/libandroid_runtime.so", 2_146_304, 0o644, 0),
    SystemFile("/system/lib64/libandroid.so", 178_176, 0o644, 0),
    SystemFile("/system/lib64/liblog.so", 78_848, 0o644, 0),
    SystemFile("/system/lib64/libz.so", 110_592, 0o644, 0),
    SystemFile("/system/lib64/libc++.so", 720_896, 0o644, 0),
    SystemFile("/system/lib64/libbinder.so", 933_888, 0o644, 0),
    SystemFile("/system/lib64/libutils.so", 151_552, 0o644, 0),
    SystemFile(LINKER, 1_683_456, 0o755, 1000),
    SystemFile(LIBC, 1_359_768, 0o644, 1000),
    SystemFile(
        "/apex/com.android.runtime/lib64/bionic/libdl.so",
        14_336,
        0o644,
        1000,
    ),
    SystemFile(
        "/apex/com.android.runtime/lib64/bionic/libm.so",
        237_568,
        0o644,
        1000,
    ),
    SystemFile(ART, 15_012_408, 0o644, 1000),
];

/// Symbolic links outside `/proc`.
const LINKS: &[(&str, &str)] = &[
    ("/etc", "/system/etc"),
    ("/bin", "/system/bin"),
    ("/system/bin/app_process", "app_process64"),
    ("/system/bin/linker64", LINKER),
    ("/system/lib64/libc.so", LIBC),
    (
        "/system/lib64/libdl.so",
        "/apex/com.android.runtime/lib64/bionic/libdl.so",
    ),
    (
        "/system/lib64/libm.so",
        "/apex/com.android.runtime/lib64/bionic/libm.so",
    ),
    ("/system/vendor", "/vendor"),
    ("/system/product", "/product"),
    ("/system/system_ext", "/system_ext"),
    ("/dev/binder", "/dev/binderfs/binder"),
];

/// Files of `/proc` an app sees the name of and nothing else.
const DENIED_PROC: &[&str] = &[
    "buddyinfo",
    "bus",
    "cgroups",
    "cmdline",
    "config.gz",
    "consoles",
    "crypto",
    "device-tree",
    "devices",
    "diskstats",
    "filesystems",
    "fs",
    "interrupts",
    "iomem",
    "irq",
    "kallsyms",
    "kmsg",
    "loadavg",
    "locks",
    "misc",
    "modules",
    "pagetypeinfo",
    "partitions",
    "sched_debug",
    "slabinfo",
    "softirqs",
    "stat",
    "swaps",
    "sysrq-trigger",
    "timer_list",
    "uptime",
    "version",
    "vmallocinfo",
    "vmstat",
    "zoneinfo",
];

/// Entries of `/system` on a Pixel.
const SYSTEM_ENTRIES: &[&str] = &[
    "apex",
    "app",
    "bin",
    "build.prop",
    "etc",
    "fonts",
    "framework",
    "lib",
    "lib64",
    "priv-app",
    "product",
    "system_ext",
    "usr",
    "vendor",
];

/// The files of `/proc/<pid>` [`ProcessView`] writes, and its links and directories.
const PROCESS_ENTRIES: &[&str] = &[
    "attr",
    "cgroup",
    "cmdline",
    "comm",
    "cwd",
    "exe",
    "fd",
    "maps",
    "mountinfo",
    "mounts",
    "net",
    "oom_score_adj",
    "root",
    "stat",
    "statm",
    "status",
    "task",
    "wchan",
];

/// One line of `/proc/<pid>/maps`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mapping {
    /// First address.
    pub start: u64,
    /// First address past it.
    pub end: u64,
    /// `r-xp` and the like.
    pub perms: &'static str,
    /// Offset in the file.
    pub offset: u64,
    /// File path or `[name]`, empty for unnamed memory.
    pub name: String,
}

const PAGE: u64 = 4096;
/// The build stamps every file of the system images with this time.
const IMAGE_TIME: i64 = 1_230_768_000;
/// The process started two seconds before the app's code runs, in clock ticks since boot.
const START_TICKS: u32 = 359_800;

/// The emulated app process and its device, as `/proc`, `/sys` and the system partitions show
/// them to the app.
pub struct ProcessView<'a> {
    /// The device.
    pub device: DeviceProfile,
    /// The process.
    pub id: ProcessIdentity,
    /// `argv[0]`: the package name, or the name the manifest gives the process.
    pub name: &'a str,
    /// Where the app is installed.
    pub install: &'a AppInstallPaths,
    /// Length of `base.apk`.
    pub apk_size: u64,
    /// The process's open files besides the standard three: `(fd, path)`.
    pub fds: Vec<(i32, String)>,
    /// Seconds since 1970.
    pub now: i64,
}

impl ProcessView<'_> {
    /// `stat(2)`, or `lstat(2)` without `follow`.
    pub fn stat(&self, path: &str, follow: bool) -> Result<FileStat, Errno> {
        let path = self.resolve(path, follow)?;
        let node = self.node(&path).ok_or(Errno::ENOENT)?;
        let (dev, ino) = file_identity(&path);
        let of_kernel = path.starts_with("/proc") || path.starts_with("/sys/") || path == "/sys";
        let mut stat = FileStat {
            ino,
            dev,
            mtime: if of_kernel || path.starts_with("/dev") {
                self.now
            } else {
                IMAGE_TIME
            },
            ..FileStat::default()
        };
        // The files belong to root, because an app process is not dumpable.
        if matches!(node, Node::Dir(_)) && self.of_process(&path).is_some_and(|p| p.0 != "fd") {
            (stat.uid, stat.gid) = (self.id.uid, self.id.uid);
        }
        match node {
            Node::Denied => return Err(Errno::EACCES),
            Node::Text(bytes) => {
                stat.mode = S_IFREG | if of_kernel { 0o444 } else { 0o644 };
                // The kernel writes its files as they are read, and knows no length.
                if !of_kernel {
                    stat.size = bytes.len() as u64;
                } else if path.starts_with("/sys/") {
                    stat.size = PAGE;
                }
            }
            Node::Dir(_) | Node::Closed => {
                stat.mode = S_IFDIR
                    | match path.as_str() {
                        "/system/bin" => 0o751,
                        _ if path.starts_with("/proc/") && path.ends_with("/fd") => 0o500,
                        _ if of_kernel && !path.starts_with("/sys/") => 0o555,
                        _ => 0o755,
                    };
                stat.gid = if path == "/system/bin" {
                    2000
                } else {
                    stat.gid
                };
                stat.size = if of_kernel { 0 } else { PAGE };
            }
            Node::Link(to) => {
                stat.mode = S_IFLNK | 0o777;
                stat.size = if of_kernel { 0 } else { to.len() as u64 };
                stat.link = Some(to);
            }
            Node::Image(SystemFile(_, size, mode, gid)) => {
                stat.mode = S_IFREG | mode;
                stat.size = size;
                stat.gid = gid;
            }
            Node::Device => stat.mode = S_IFCHR | 0o666,
        }
        Ok(stat)
    }

    /// Whether `access(path, F_OK)` succeeds.
    #[must_use]
    pub fn exists(&self, path: &str) -> bool {
        self.resolve(path, true)
            .is_ok_and(|p| self.node(&p).is_some())
    }

    /// The content of a file.
    pub fn read(&self, path: &str) -> Result<Vec<u8>, ReadError> {
        let path = self.resolve(path, true).map_err(ReadError::Errno)?;
        match self.node(&path) {
            None => Err(ReadError::Errno(Errno::ENOENT)),
            Some(Node::Text(bytes)) => Ok(bytes),
            Some(Node::Dir(_)) if path != "/system/bin" => Err(ReadError::Errno(Errno::EISDIR)),
            Some(Node::Denied | Node::Closed | Node::Dir(_)) => {
                Err(ReadError::Errno(Errno::EACCES))
            }
            Some(Node::Image(file)) if file.2 & 0o004 == 0 => Err(ReadError::Errno(Errno::EACCES)),
            Some(Node::Image(_) | Node::Device | Node::Link(_)) => Err(ReadError::Unknown),
        }
    }

    /// The entries of a directory.
    pub fn list(&self, path: &str) -> Result<Vec<String>, Errno> {
        let path = self.resolve(path, true)?;
        match self.node(&path) {
            None => Err(Errno::ENOENT),
            Some(Node::Closed | Node::Denied) => Err(Errno::EACCES),
            // `rwxr-x--x root:shell`.
            Some(Node::Dir(_)) if path == "/system/bin" => Err(Errno::EACCES),
            Some(Node::Dir(names)) => Ok(names),
            Some(_) => Err(Errno::ENOTDIR),
        }
    }

    /// Follows the symbolic links of `path`, the last component's only with `follow`.
    pub fn resolve(&self, path: &str, follow: bool) -> Result<String, Errno> {
        resolve_links(path, follow, |p| match self.node(p) {
            Some(Node::Link(to)) => Ok(Some(to)),
            _ => Ok(None),
        })
    }

    /// The part of `path` below `/proc/<pid>` or one of its threads, with that thread's name.
    fn of_process<'p>(&self, path: &'p str) -> Option<(&'p str, u32, String)> {
        let rest = path.strip_prefix("/proc/")?;
        let (pid, rest) = rest.split_once('/').unwrap_or((rest, ""));
        if pid.parse() != Ok(self.id.pid) {
            return None;
        }
        let Some(thread) = rest.strip_prefix("task/") else {
            return Some((rest, self.id.pid, self.main_comm().to_owned()));
        };
        let (tid, rest) = thread.split_once('/').unwrap_or((thread, ""));
        let tid: u32 = tid.parse().ok()?;
        let name = match tid.checked_sub(self.id.pid)? {
            0 => self.main_comm().to_owned(),
            n => RUNTIME_THREADS
                .get(n as usize - 1)?
                .replace(":_", &format!(":{}_", self.id.pid)),
        };
        Some((rest, tid, name))
    }

    /// `TASK_COMM_LEN` leaves 15 bytes; ART keeps the end of a longer package name.
    fn main_comm(&self) -> &str {
        let from = self.name.len().saturating_sub(15);
        self.name.get(from..).unwrap_or(self.name)
    }

    fn node(&self, path: &str) -> Option<Node> {
        if let Some(node) = self.process_node(path) {
            return Some(node);
        }
        let text = |s: String| Some(Node::Text(s.into_bytes()));
        let hw = hardware(self.device);
        let last_cpu = hw.count.saturating_sub(1);
        match path {
            "/"
            | "/sys"
            | "/dev"
            | "/sys/devices"
            | "/sys/class"
            | "/sys/kernel"
            | "/sys/devices/system"
            | "/apex" => return Some(Node::Closed),
            "/proc/sys" => return Some(Node::Dir(vec!["kernel".to_owned()])),
            "/proc/sys/kernel" => {
                let names = ["osrelease", "ostype", "random", "version"];
                return Some(Node::Dir(names.map(str::to_owned).to_vec()));
            }
            "/proc/sys/kernel/random" => {
                return Some(Node::Dir(vec!["boot_id".to_owned()]));
            }
            "/proc" => {
                let mut names = vec![self.id.pid.to_string()];
                names.extend(
                    ["cpuinfo", "meminfo", "mounts", "net", "self", "sys"].map(str::to_owned),
                );
                names.push("thread-self".to_owned());
                names.extend(DENIED_PROC.iter().map(|&s| s.to_owned()));
                return Some(Node::Dir(names));
            }
            "/proc/self" => return Some(Node::Link(self.id.pid.to_string())),
            "/proc/thread-self" => {
                return Some(Node::Link(format!("{0}/task/{0}", self.id.pid)));
            }
            "/proc/mounts" => return Some(Node::Link("self/mounts".to_owned())),
            "/proc/net" => return Some(Node::Link("self/net".to_owned())),
            "/proc/cpuinfo" => return text(cpuinfo(&hw)),
            "/proc/meminfo" => return text(meminfo(hw.ram_kb)),
            "/proc/sys/kernel/random/boot_id" => return text(format!("{BOOT_ID}\n")),
            "/sys/devices/system/cpu/present"
            | "/sys/devices/system/cpu/possible"
            | "/sys/devices/system/cpu/online" => return text(format!("0-{last_cpu}\n")),
            "/sys/devices/system/cpu" => {
                let mut names: Vec<String> = (0..hw.count).map(|n| format!("cpu{n}")).collect();
                names.extend(["online", "possible", "present"].map(str::to_owned));
                return Some(Node::Dir(names));
            }
            "/system/etc/hosts" => {
                return text(
                    "127.0.0.1       localhost\n::1             ip6-localhost\n".to_owned(),
                );
            }
            "/system" => {
                return Some(Node::Dir(
                    SYSTEM_ENTRIES.iter().map(|&s| s.to_owned()).collect(),
                ));
            }
            "/vendor" | "/product" | "/system_ext" | "/odm" => {
                return Some(Node::Dir(Vec::new()));
            }
            "/dev/null"
            | "/dev/zero"
            | "/dev/random"
            | "/dev/urandom"
            | "/dev/ashmem"
            | "/dev/binderfs/binder" => return Some(Node::Device),
            _ => {}
        }
        if let Some(name) = path.strip_prefix("/proc/") {
            let denied = DENIED_PROC.contains(&name)
                || [
                    "sys/kernel/osrelease",
                    "sys/kernel/version",
                    "sys/kernel/ostype",
                ]
                .contains(&name);
            return denied.then_some(Node::Denied);
        }
        if let Some(cpu) = path.strip_prefix("/sys/devices/system/cpu/cpu") {
            let (n, rest) = cpu.split_once('/').unwrap_or((cpu, ""));
            let (_, khz) = n
                .parse::<usize>()
                .ok()
                .filter(|&n| n < hw.count)
                .and_then(|n| hw.cores.get(n))?;
            return match rest {
                "" => Some(Node::Dir(vec!["cpufreq".to_owned()])),
                "cpufreq" => Some(Node::Dir(vec!["cpuinfo_max_freq".to_owned()])),
                "cpufreq/cpuinfo_max_freq" => text(format!("{khz}\n")),
                _ => None,
            };
        }
        if let Some((_, to)) = LINKS.iter().find(|(from, _)| *from == path) {
            return Some(Node::Link((*to).to_owned()));
        }
        if let Some(file) = SYSTEM_FILES.iter().find(|f| f.0 == path) {
            return Some(Node::Image(*file));
        }
        // A directory above one of the files or links.
        let prefix = format!("{path}/");
        let mut names: Vec<String> = SYSTEM_FILES
            .iter()
            .map(|f| f.0)
            .chain(LINKS.iter().map(|(from, _)| *from))
            .chain(["/system/etc/hosts", "/dev/binderfs/binder"])
            .filter_map(|p| p.strip_prefix(&prefix)?.split('/').next())
            .map(str::to_owned)
            .collect();
        names.sort();
        names.dedup();
        (!names.is_empty()).then_some(Node::Dir(names))
    }

    /// A path below `/proc/<pid>`.
    fn process_node(&self, path: &str) -> Option<Node> {
        let (file, tid, comm) = self.of_process(path)?;
        let is_thread = path.contains("/task/");
        let text = |s: String| Some(Node::Text(s.into_bytes()));
        match file {
            "" => {
                let names = PROCESS_ENTRIES
                    .iter()
                    .filter(|&&n| !(is_thread && n == "task"))
                    .map(|&n| n.to_owned());
                Some(Node::Dir(names.collect()))
            }
            "cmdline" => text(format!("{}\0", self.name)),
            "comm" => text(format!("{comm}\n")),
            "status" => text(self.status(tid, &comm)),
            "stat" => text(self.stat_line(tid, &comm)),
            "statm" => {
                let (total, resident, shared, data) = self.memory();
                text(format!("{total} {resident} {shared} 2 0 {data} 0\n"))
            }
            "maps" => text(render_maps(&self.maps())),
            "mounts" => text(MOUNTS.to_owned()),
            "mountinfo" => text(mountinfo()),
            "cgroup" => text(format!(
                "3:cpuset:/top-app\n2:cpu:/top-app\n1:blkio:/\n0::/uid_{}/pid_{}\n",
                self.id.uid, self.id.pid
            )),
            "attr" => Some(Node::Dir(vec!["current".to_owned()])),
            "attr/current" => {
                // `levelFrom=all`: categories from the app id and the user id (0).
                let app = self.id.uid % 100_000 - 10_000;
                text(format!(
                    "u:r:untrusted_app:s0:c{},c{},c512,c768\0",
                    app & 0xff,
                    256 + (app >> 8)
                ))
            }
            "oom_score_adj" => text("0\n".to_owned()),
            "wchan" => text("0".to_owned()),
            "cwd" | "root" => Some(Node::Link("/".to_owned())),
            "exe" => Some(Node::Link(APP_PROCESS64.to_owned())),
            "net" => Some(Node::Closed),
            "task" if !is_thread => Some(Node::Dir(
                (0..=RUNTIME_THREADS.len() as u32)
                    .map(|n| (self.id.pid + n).to_string())
                    .collect(),
            )),
            "fd" => {
                let mut fds: Vec<i32> = vec![0, 1, 2];
                fds.extend(self.fds.iter().map(|(fd, _)| *fd));
                Some(Node::Dir(fds.iter().map(i32::to_string).collect()))
            }
            _ => {
                if let Some(entry) = file.strip_prefix("net/") {
                    return ["arp", "dev", "route", "tcp", "tcp6", "udp", "udp6", "unix"]
                        .contains(&entry)
                        .then_some(Node::Denied);
                }
                let fd: i32 = file.strip_prefix("fd/")?.parse().ok()?;
                if (0..3).contains(&fd) {
                    return Some(Node::Link("/dev/null".to_owned()));
                }
                let (_, to) = self.fds.iter().find(|(n, _)| *n == fd)?;
                Some(Node::Link(to.clone()))
            }
        }
    }

    /// Total, resident and shared pages, and pages of data.
    fn memory(&self) -> (u64, u64, u64, u64) {
        let (mut total, mut file, mut anon) = (0, 0, 0);
        for m in self.maps() {
            let pages = (m.end - m.start) / PAGE;
            total += pages;
            if m.name.starts_with('/') {
                file += pages;
            } else if m.perms.contains('w') {
                anon += pages;
            }
        }
        // Reserved heap is mostly untouched.
        let shared = file / 2;
        (total, shared + anon / 16, shared, anon)
    }

    /// `proc_pid_status` of the 6.1 GKI kernel.
    fn status(&self, tid: u32, comm: &str) -> String {
        let ProcessIdentity { pid, ppid, uid } = self.id;
        let hw = hardware(self.device);
        let app = uid % 100_000 - 10_000;
        let (total, resident, shared, data) = self.memory();
        let kb = |pages: u64| pages * PAGE / 1024;
        let text_kb = 8;
        let lib_kb = self
            .maps()
            .iter()
            .filter(|m| m.perms.contains('x') && m.name.starts_with('/'))
            .map(|m| (m.end - m.start) / 1024)
            .sum::<u64>()
            .saturating_sub(text_kb);
        let mut s = String::new();
        let _ = write!(
            s,
            "Name:\t{comm}\nUmask:\t0077\nState:\tR (running)\nTgid:\t{pid}\nNgid:\t0\n\
             Pid:\t{tid}\nPPid:\t{ppid}\nTracerPid:\t0\n\
             Uid:\t{uid}\t{uid}\t{uid}\t{uid}\nGid:\t{uid}\t{uid}\t{uid}\t{uid}\n\
             FDSize:\t256\nGroups:\t3003 9997 {} {} \n",
            20_000 + app,
            50_000 + app,
        );
        for (name, value) in [
            ("VmPeak", kb(total)),
            ("VmSize", kb(total)),
            ("VmLck", 0),
            ("VmPin", 0),
            ("VmHWM", kb(resident)),
            ("VmRSS", kb(resident)),
            ("RssAnon", kb(resident - shared)),
            ("RssFile", kb(shared)),
            ("RssShmem", 0),
            ("VmData", kb(data)),
            ("VmStk", 8192),
            ("VmExe", text_kb),
            ("VmLib", lib_kb),
            ("VmPTE", kb(total / 512 + total / 262_144 + 1)),
            ("VmSwap", 0),
        ] {
            let _ = writeln!(s, "{name}:\t{value:>8} kB");
        }
        let _ = write!(
            s,
            "CoreDumping:\t0\nTHP_enabled:\t1\nThreads:\t{}\nSigQ:\t0/{}\n\
             SigPnd:\t0000000000000000\nShdPnd:\t0000000000000000\nSigBlk:\t0000000080001204\n\
             SigIgn:\t0000000000000001\nSigCgt:\t0000006e400084f8\nCapInh:\t0000000000000000\n\
             CapPrm:\t0000000000000000\nCapEff:\t0000000000000000\nCapBnd:\t0000000000000000\n\
             CapAmb:\t0000000000000000\nNoNewPrivs:\t0\nSeccomp:\t2\nSeccomp_filters:\t1\n\
             Speculation_Store_Bypass:\tthread vulnerable\nSpeculationIndirectBranch:\tunknown\n\
             Cpus_allowed:\t{:x}\nCpus_allowed_list:\t0-{}\nMems_allowed:\t1\n\
             Mems_allowed_list:\t0\nvoluntary_ctxt_switches:\t312\n\
             nonvoluntary_ctxt_switches:\t95\n",
            RUNTIME_THREADS.len() + 1,
            // `max_threads / 2` with 16 kB stacks.
            hw.ram_kb / 4 / 32,
            (1u32 << hw.count) - 1,
            hw.count.saturating_sub(1),
        );
        s
    }

    fn stat_line(&self, tid: u32, comm: &str) -> String {
        let (total, resident, _, _) = self.memory();
        format!(
            "{tid} ({comm}) R {ppid} {ppid} 0 0 -1 4194624 12269 0 96 0 38 14 0 0 10 -10 {threads} \
             0 {START_TICKS} {vsize} {resident} 18446744073709551615 392265138176 392265142632 \
             549312328464 0 0 0 4612 1 1073775864 0 0 0 17 2 0 0 0 0 0 0 0 0 0 0 0 0 0\n",
            ppid = self.id.ppid,
            threads = RUNTIME_THREADS.len() + 1,
            vsize = total * PAGE,
        )
    }

    /// The memory of the process in address order: what it inherits from the zygote, and
    /// `base.apk`. No library of the app is loaded without a native bridge.
    #[must_use]
    pub fn maps(&self) -> Vec<Mapping> {
        let mut out = Vec::new();
        let mut add = |start: u64, size: u64, perms: &'static str, offset: u64, name: &str| {
            out.push(Mapping {
                start,
                end: start + size,
                perms,
                offset,
                name: name.to_owned(),
            });
        };
        let mb = 1024 * 1024;
        add(0x0200_0000, 256 * mb, "rw-p", 0, "[anon:dalvik-main space]");
        add(
            0x2200_0000,
            256 * mb,
            "rw-p",
            0,
            "[anon:dalvik-free list large object space]",
        );
        for (start, perms, offset, name) in [
            (0x4202_0000, "r--s", 0, "/memfd:jit-zygote-cache (deleted)"),
            (
                0x4402_0000,
                "r-xs",
                32 * mb,
                "/memfd:jit-zygote-cache (deleted)",
            ),
            (0x4620_0000, "rw-p", 0, "[anon:dalvik-LinearAlloc]"),
            (0x4836_3000, "r--s", 0, "/memfd:jit-cache (deleted)"),
            (0x4a36_3000, "r-xs", 32 * mb, "/memfd:jit-cache (deleted)"),
        ] {
            add(start, 32 * mb, perms, offset, name);
        }
        add(
            0x6ffe_8000,
            0x14d_8000,
            "rw-p",
            0,
            "[anon:dalvik-/data/misc/apexdata/com.android.art/dalvik-cache/boot.art]",
        );
        add(0x714c_0000, 0x30_0000, "r--p", 0, BOOT_OAT);
        add(0x717c_0000, 0x9c_a000, "r-xp", 0x30_0000, BOOT_OAT);
        add(
            0x7237_4000,
            0x46_e000,
            "rw-p",
            0,
            "[anon:dalvik-zygote space]",
        );
        add(
            0x727e_2000,
            0x3_6000,
            "rw-p",
            0,
            "[anon:dalvik-non moving space]",
        );
        add(
            0xebad_6000,
            PAGE,
            "---p",
            0,
            "[anon:dalvik-Sentinel fault page]",
        );
        add(0x5b_54d2_c000, 0x2000, "r--p", 0, APP_PROCESS64);
        add(0x5b_54d3_0000, 0x2000, "r-xp", 0x4000, APP_PROCESS64);
        add(0x5b_54d3_4000, 0x1000, "r--p", 0x8000, APP_PROCESS64);
        add(0x5b_54d3_8000, 0x1000, "rw-p", 0xc000, APP_PROCESS64);
        for n in 1..=RUNTIME_THREADS.len() as u64 {
            let at = 0x73_2000_0000 + (RUNTIME_THREADS.len() as u64 - n) * 0x11_0000;
            let name = format!("[anon:stack_and_tls:{}]", u64::from(self.id.pid) + n);
            add(at, PAGE, "---p", 0, &name);
            add(at + PAGE, 0x10_7000, "rw-p", 0, &name);
        }
        let apk = self.install.base_apk();
        if self.apk_size > 0 {
            add(
                0x75_0000_0000,
                self.apk_size.next_multiple_of(PAGE),
                "r--p",
                0,
                &apk,
            );
        }
        let mut at = 0x7a_1000_0000;
        for file in SYSTEM_FILES {
            if !file.0.contains("/lib64/") {
                continue;
            }
            // Read-only data, code, relocated data, data.
            let pages = file.1.div_ceil(PAGE);
            let (code, relro) = (pages / 3, pages - 1 - pages / 24);
            for (from, to, perms) in [
                (0, code, "r--p"),
                (code, relro, "r-xp"),
                (relro, pages - 1, "r--p"),
                (pages - 1, pages, "rw-p"),
            ] {
                if to > from {
                    add(
                        at + from * PAGE,
                        (to - from) * PAGE,
                        perms,
                        from * PAGE,
                        file.0,
                    );
                }
            }
            at = (at + pages * PAGE + 0x1_0000).next_multiple_of(0x1_0000);
        }
        add(0x7c_5a10_0000, 0x4_0000, "rw-p", 0, "[anon:scudo:primary]");
        add(0x7c_5a20_0000, 0x4000, "r--p", 0, "[vvar]");
        add(0x7c_5a20_4000, 0x1000, "r-xp", 0, "[vdso]");
        add(0x7c_5a21_0000, 0x6_0000, "r--p", 0, LINKER);
        add(0x7c_5a27_0000, 0x10_0000, "r-xp", 0x6_0000, LINKER);
        add(0x7c_5a37_0000, 0xb000, "rw-p", 0x16_0000, LINKER);
        add(0x7f_e5a0_0000, 8 * mb, "rw-p", 0, "[stack]");
        out.sort_by_key(|m| m.start);
        out
    }
}

/// Follows symbolic links as `namei(7)` does: `link` gives the target of a path that is one.
pub(crate) fn resolve_links(
    path: &str,
    follow: bool,
    link: impl Fn(&str) -> Result<Option<String>, Errno>,
) -> Result<String, Errno> {
    const MAX_LINKS: usize = 40;
    let mut todo: Vec<String> = path
        .rsplit('/')
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    let mut done = String::new();
    let mut followed = 0;
    while let Some(part) = todo.pop() {
        match part.as_str() {
            "." => continue,
            ".." => {
                done.truncate(done.rfind('/').unwrap_or(0));
                continue;
            }
            _ => {}
        }
        let next = format!("{done}/{part}");
        let target = if todo.is_empty() && !follow {
            None
        } else {
            link(&next)?
        };
        let Some(target) = target else {
            done = next;
            continue;
        };
        followed += 1;
        if followed > MAX_LINKS {
            return Err(Errno::ELOOP);
        }
        if target.starts_with('/') {
            done.clear();
        }
        todo.extend(
            target
                .rsplit('/')
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
        );
    }
    Ok(if done.is_empty() {
        "/".to_owned()
    } else {
        done
    })
}

/// `seq_file` pads the columns before the name to 73.
fn render_maps(maps: &[Mapping]) -> String {
    let mut out = String::new();
    for m in maps {
        let (major, minor, ino) = if m.name.starts_with("/memfd:") {
            (0, 1, 5128)
        } else if m.name.starts_with('/') {
            let (dev, ino) = file_identity(&m.name);
            (dev >> 8, dev & 0xff, ino)
        } else {
            (0, 0, 0)
        };
        let line = format!(
            "{:08x}-{:08x} {} {:08x} {major:02x}:{minor:02x} {ino} ",
            m.start, m.end, m.perms, m.offset
        );
        let _ = writeln!(out, "{line:<72} {}", m.name);
    }
    out
}

fn cpuinfo(hw: &Hardware) -> String {
    let mut out = String::new();
    for (n, (midr, _)) in hw.cores.iter().take(hw.count).enumerate() {
        let _ = write!(
            out,
            "processor\t: {n}\nBogoMIPS\t: 49.15\n\
             Features\t: fp asimd evtstrm aes pmull sha1 sha2 crc32 atomics fphp asimdhp cpuid \
             asimdrdm jscvt fcma lrcpc dcpop sha3 sm3 sm4 asimddp sha512 asimdfhm ilrcpc flagm \
             sb dcpodp flagm2 frint\n\
             CPU implementer\t: 0x{:02x}\nCPU architecture: 8\nCPU variant\t: 0x{:x}\n\
             CPU part\t: 0x{:03x}\nCPU revision\t: {}\n\n",
            midr >> 24,
            midr >> 20 & 0xf,
            midr >> 4 & 0xfff,
            midr & 0xf,
        );
    }
    out
}

/// The figures of a Pixel 8 in use, scaled to the memory of this device.
fn meminfo(total: u64) -> String {
    let scaled = |kb: u64| kb * total / 7_753_000;
    let mut out = String::new();
    for (name, kb) in [
        ("MemTotal", total),
        ("MemFree", total / 32),
        ("MemAvailable", total * 3 / 10),
        ("Buffers", 1860),
        ("Cached", total * 9 / 25),
        ("SwapCached", 34_824),
        ("Active", scaled(2_944_308)),
        ("Inactive", scaled(1_777_912)),
        ("Active(anon)", scaled(1_593_228)),
        ("Inactive(anon)", scaled(658_352)),
        ("Active(file)", scaled(1_351_080)),
        ("Inactive(file)", scaled(1_119_560)),
        ("Unevictable", 270_872),
        ("Mlocked", 270_872),
        ("SwapTotal", total / 2),
        ("SwapFree", total * 8 / 25),
        ("Dirty", 156),
        ("Writeback", 0),
        ("AnonPages", scaled(2_205_456)),
        ("Mapped", scaled(2_123_572)),
        ("Shmem", 42_428),
        ("KReclaimable", scaled(138_364)),
        ("Slab", scaled(644_436)),
        ("SReclaimable", scaled(138_232)),
        ("SUnreclaim", scaled(506_204)),
        ("KernelStack", 120_752),
        ("ShadowCallStack", 0),
        ("PageTables", 261_192),
        ("CommitLimit", total),
        ("Committed_AS", 222_217_104),
        ("VmallocTotal", 259_653_632),
        ("VmallocUsed", 286_924),
        ("VmallocChunk", 0),
        ("Percpu", 20_484),
        ("CmaTotal", 692_224),
        ("CmaFree", 232),
    ] {
        let _ = writeln!(out, "{:<15} {kb:>8} kB", format!("{name}:"));
    }
    out
}

/// `/proc/<pid>/mountinfo` of [`MOUNTS`]. The namespace of an app is a slave of the system's.
fn mountinfo() -> String {
    const ROOT_ID: usize = 21;
    let mut out = String::new();
    for (n, line) in MOUNTS.lines().enumerate() {
        let fields: Vec<&str> = line.split(' ').collect();
        let [source, target, kind, options, ..] = fields[..] else {
            continue;
        };
        let device = match source.strip_prefix("/dev/block/dm-") {
            Some(minor) => format!("254:{minor}"),
            None => format!("0:{}", n + 17),
        };
        let parent = if n == 0 { 1 } else { ROOT_ID };
        let access = options.split(',').next().unwrap_or_default();
        let _ = writeln!(
            out,
            "{} {parent} {device} / {target} {options} master:{} - {kind} {source} {access},seclabel",
            ROOT_ID + n,
            n + 1,
        );
    }
    out
}

/// The mounts of an app's namespace that a locked device has.
const MOUNTS: &str = "\
/dev/block/dm-7 / ext4 ro,seclabel,noatime 0 0
tmpfs /dev tmpfs rw,seclabel,nosuid,relatime,size=5913968k,nr_inodes=1478492,mode=755 0 0
devpts /dev/pts devpts rw,seclabel,relatime,mode=600,ptmxmode=000 0 0
none /dev/blkio cgroup rw,nosuid,nodev,noexec,relatime,blkio 0 0
none /dev/cpuctl cgroup rw,nosuid,nodev,noexec,relatime,cpu 0 0
none /dev/cpuset cgroup rw,nosuid,nodev,noexec,relatime,cpuset,noprefix,cpuset_v2_mode 0 0
binder /dev/binderfs binder rw,relatime,max=1048576,stats=global 0 0
proc /proc proc rw,relatime,gid=3009,hidepid=invisible 0 0
sysfs /sys sysfs rw,seclabel,relatime 0 0
selinuxfs /sys/fs/selinux selinuxfs rw,relatime 0 0
none /sys/fs/cgroup cgroup2 rw,nosuid,nodev,noexec,relatime,memory_recursiveprot 0 0
tracefs /sys/kernel/tracing tracefs rw,seclabel,relatime,gid=3012 0 0
none /sys/fs/fuse/connections fusectl rw,relatime 0 0
bpf /sys/fs/bpf bpf rw,nosuid,nodev,noexec,relatime 0 0
pstore /sys/fs/pstore pstore rw,seclabel,nosuid,nodev,noexec,relatime 0 0
tmpfs /mnt tmpfs rw,seclabel,nosuid,nodev,noexec,relatime,size=5913968k,nr_inodes=1478492,mode=755,gid=1000 0 0
/dev/block/dm-8 /system_dlkm ext4 ro,seclabel,noatime 0 0
/dev/block/dm-9 /system_ext ext4 ro,seclabel,noatime 0 0
/dev/block/dm-10 /product ext4 ro,seclabel,noatime 0 0
/dev/block/dm-11 /vendor ext4 ro,seclabel,noatime 0 0
/dev/block/dm-12 /vendor_dlkm ext4 ro,seclabel,noatime 0 0
tmpfs /apex tmpfs rw,seclabel,nosuid,nodev,noexec,relatime,mode=755 0 0
/dev/block/dm-33 /apex/com.android.conscrypt ext4 ro,dirsync,seclabel,nodev,noatime 0 0
/dev/block/dm-36 /apex/com.android.art ext4 ro,dirsync,seclabel,nodev,noatime 0 0
/dev/block/dm-18 /apex/com.android.tzdata ext4 ro,dirsync,seclabel,nodev,noatime 0 0
/dev/block/loop9 /apex/com.android.i18n ext4 ro,dirsync,seclabel,nodev,noatime 0 0
/dev/block/loop10 /apex/com.android.runtime ext4 ro,dirsync,seclabel,nodev,noatime 0 0
tmpfs /linkerconfig tmpfs rw,seclabel,nosuid,nodev,noexec,relatime,mode=755 0 0
/dev/block/dm-61 /data f2fs rw,lazytime,seclabel,nosuid,nodev,noatime,background_gc=on,nogc_merge,discard,discard_unit=block,user_xattr,inline_xattr,acl,inline_data,inline_dentry,flush_merge,barrier,extent_cache,mode=adaptive,active_logs=6,reserve_root=32768,resuid=0,resgid=1065,inlinecrypt,alloc_mode=default,checkpoint_merge,fsync_mode=nobarrier 0 0
/dev/block/dm-61 /data/user/0 f2fs rw,lazytime,seclabel,nosuid,nodev,noatime,background_gc=on,nogc_merge,discard,discard_unit=block,user_xattr,inline_xattr,acl,inline_data,inline_dentry,flush_merge,barrier,extent_cache,mode=adaptive,active_logs=6,reserve_root=32768,resuid=0,resgid=1065,inlinecrypt,alloc_mode=default,checkpoint_merge,fsync_mode=nobarrier 0 0
tmpfs /tmp tmpfs rw,seclabel,relatime 0 0
tmpfs /storage tmpfs rw,seclabel,nosuid,nodev,noexec,relatime,size=5913968k,nr_inodes=1478492,mode=755,gid=1000 0 0
/dev/fuse /storage/emulated fuse rw,nosuid,nodev,noexec,noatime,user_id=0,group_id=0,allow_other 0 0
";

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// The files of one process agree with each other.
    #[test]
    fn the_files_of_the_process_agree() {
        let install = AppInstallPaths::new("com.acme.app", 34);
        let view = ProcessView {
            device: DeviceProfile::Pixel8Pro,
            id: APP_PROCESS,
            name: "com.acme.app",
            install: &install,
            apk_size: 10_000,
            fds: vec![(100, install.base_apk())],
            now: 0,
        };
        let read = |path: &str| String::from_utf8(view.read(path).unwrap()).unwrap();
        let maps = view.maps();
        assert!(maps.iter().all(|m| m.start < m.end));
        assert!(
            maps.windows(2).all(|m| m[0].end <= m[1].start),
            "mappings overlap"
        );
        assert!(read("/proc/self/maps").contains(&install.base_apk()));

        let status = read("/proc/10420/status");
        let field = |name: &str| {
            let line = status.lines().find(|l| l.starts_with(name)).unwrap();
            line.split_whitespace().nth(1).unwrap().to_owned()
        };
        let total: u64 = maps.iter().map(|m| (m.end - m.start) / 1024).sum();
        assert_eq!(field("VmSize:"), total.to_string());
        let tasks = view.list("/proc/self/task").unwrap();
        assert_eq!(field("Threads:"), tasks.len().to_string());
        assert_eq!(
            read(&format!("/proc/self/task/{}/comm", tasks.get(1).unwrap())),
            "Signal Catcher\n"
        );
        assert_eq!(
            view.resolve("/proc/self/fd/100", true).unwrap(),
            install.base_apk()
        );
        assert_eq!(
            read("/proc/cpuinfo").matches("processor").count(),
            view.list("/sys/devices/system/cpu")
                .unwrap()
                .iter()
                .filter(|n| n.starts_with("cpu"))
                .count()
        );
    }
}

//! Who the process is: `android.system.Os` identity and `uname`, `android.os.Process`,
//! `UserHandle` and `Binder`. The numbers and strings come from [`crate::device`].

use super::ClassDef;
use super::builtins::make_native;
use super::files;
use super::support::{Handled, arg, int, ret_bool, ret_int, void, with};
use crate::device::{APP_PID, APP_PPID, APP_UID, START_UPTIME_MS, UIDS_PER_USER, app_environment};
use crate::eval::Evaluator;
use crate::procfs::Errno;
use crate::refusal::{EvalResult, Reason, refuse};
use crate::value::EvalValue;

/// `android.system.StructUtsname` of the kernel the profile names.
#[derive(Debug)]
struct StructUtsname {
    release: &'static str,
    version: &'static str,
}

native_object!(StructUtsname, _s => "Landroid/system/StructUtsname;");

fn utsname_field(
    ev: &mut Evaluator<'_, '_>,
    h: &super::NativeHandle,
    name: &str,
    _: &str,
) -> EvalResult<Option<EvalValue>> {
    ev.charge(1)?;
    let text = with::<StructUtsname, _>(h, |u| match name {
        "sysname" => "Linux",
        "nodename" => "localhost",
        "release" => u.release,
        "version" => u.version,
        _ => "aarch64",
    })?;
    ev.alloc_str(text).map(Some)
}

class! {
    STRUCT_UTSNAME = "Landroid/system/StructUtsname;" extends "Ljava/lang/Object;" implements [];
    iget "sysname" "Ljava/lang/String;" => utsname_field;
    iget "nodename" "Ljava/lang/String;" => utsname_field;
    iget "release" "Ljava/lang/String;" => utsname_field;
    iget "version" "Ljava/lang/String;" => utsname_field;
    iget "machine" "Ljava/lang/String;" => utsname_field;
}

/// A process or user id of the app itself, or of its parent.
fn identity(ev: &mut Evaluator<'_, '_>, _: &str, name: &str, _: &str, _: &[EvalValue]) -> Handled {
    ev.charge(1)?;
    ret_int(match name {
        "getpid" | "myPid" | "getCallingPid" => APP_PID,
        "getppid" | "myPpid" => APP_PPID,
        "gettid" | "myTid" => return ev.current_tid().map(|t| Some(EvalValue::I32(t))),
        "myUserId" => APP_UID / UIDS_PER_USER,
        // Real and effective ids, and the group the app is alone in.
        _ => APP_UID,
    })
}

/// bionic's `_SC_*` numbers with the answer of `sysconf`, for the names whose answer follows
/// from bionic, the kernel's defaults for an app, or the profile.
const SYSCONF: [(&str, i32); 20] = [
    ("_SC_ARG_MAX", 0x00),
    ("_SC_CLK_TCK", 0x06),
    ("_SC_NGROUPS_MAX", 0x0a),
    ("_SC_OPEN_MAX", 0x0b),
    ("_SC_VERSION", 0x19),
    ("_SC_STREAM_MAX", 0x1b),
    ("_SC_ATEXIT_MAX", 0x25),
    ("_SC_IOV_MAX", 0x26),
    ("_SC_PAGESIZE", 0x27),
    ("_SC_PAGE_SIZE", 0x28),
    ("_SC_GETGR_R_SIZE_MAX", 0x47),
    ("_SC_GETPW_R_SIZE_MAX", 0x48),
    ("_SC_LOGIN_NAME_MAX", 0x49),
    ("_SC_THREAD_THREADS_MAX", 0x4d),
    ("_SC_NPROCESSORS_CONF", 0x60),
    ("_SC_NPROCESSORS_ONLN", 0x61),
    ("_SC_PHYS_PAGES", 0x62),
    ("_SC_AVPHYS_PAGES", 0x63),
    ("_SC_MONOTONIC_CLOCK", 0x64),
    ("_SC_HOST_NAME_MAX", 0x6f),
];

fn sysconf_constant(
    ev: &mut Evaluator<'_, '_>,
    _: &str,
    name: &str,
    _: &str,
) -> EvalResult<EvalValue> {
    ev.charge(1)?;
    match SYSCONF.iter().find(|(n, _)| *n == name) {
        Some((_, v)) => Ok(EvalValue::I32(*v)),
        None => refuse(Reason::Unmodelled, "OsConstants constant"),
    }
}

fn sysconf(ev: &mut Evaluator<'_, '_>, _: &str, _: &str, _: &str, args: &[EvalValue]) -> Handled {
    ev.charge(1)?;
    let number = int(args, 0)?;
    let device = ev.policy.sandbox.device;
    let Some((name, _)) = SYSCONF.iter().find(|(_, n)| *n == number) else {
        return refuse(Reason::Unmodelled, "Os.sysconf name");
    };
    Ok(Some(EvalValue::I64(match *name {
        // A quarter of the 8 MiB stack limit.
        "_SC_ARG_MAX" => 2 << 20,
        "_SC_CLK_TCK" => 100,
        "_SC_NGROUPS_MAX" => 65_536,
        "_SC_OPEN_MAX" => 32_768,
        "_SC_VERSION" | "_SC_MONOTONIC_CLOCK" => 200_809,
        "_SC_STREAM_MAX" => 20,
        "_SC_ATEXIT_MAX" => i64::MAX,
        "_SC_IOV_MAX" | "_SC_GETGR_R_SIZE_MAX" | "_SC_GETPW_R_SIZE_MAX" => 1024,
        "_SC_LOGIN_NAME_MAX" => 256,
        "_SC_THREAD_THREADS_MAX" => -1,
        "_SC_NPROCESSORS_CONF" | "_SC_NPROCESSORS_ONLN" => i64::from(device.cores()),
        "_SC_PHYS_PAGES" => device.ram_kb() / 4,
        "_SC_AVPHYS_PAGES" => device.free_ram_kb() / 4,
        "_SC_HOST_NAME_MAX" => 255,
        _ => 4096,
    })))
}

class! {
    /// The file constants, and the `_SC_*` ones: `sysconf` answers exactly these.
    OS_CONSTANTS = "Landroid/system/OsConstants;" extends "Ljava/lang/Object;" implements [];
    sget "_SC_ARG_MAX" "I" => sysconf_constant;
    sget "_SC_CLK_TCK" "I" => sysconf_constant;
    sget "_SC_NGROUPS_MAX" "I" => sysconf_constant;
    sget "_SC_OPEN_MAX" "I" => sysconf_constant;
    sget "_SC_VERSION" "I" => sysconf_constant;
    sget "_SC_STREAM_MAX" "I" => sysconf_constant;
    sget "_SC_ATEXIT_MAX" "I" => sysconf_constant;
    sget "_SC_IOV_MAX" "I" => sysconf_constant;
    sget "_SC_PAGESIZE" "I" => sysconf_constant;
    sget "_SC_PAGE_SIZE" "I" => sysconf_constant;
    sget "_SC_GETGR_R_SIZE_MAX" "I" => sysconf_constant;
    sget "_SC_GETPW_R_SIZE_MAX" "I" => sysconf_constant;
    sget "_SC_LOGIN_NAME_MAX" "I" => sysconf_constant;
    sget "_SC_THREAD_THREADS_MAX" "I" => sysconf_constant;
    sget "_SC_NPROCESSORS_CONF" "I" => sysconf_constant;
    sget "_SC_NPROCESSORS_ONLN" "I" => sysconf_constant;
    sget "_SC_PHYS_PAGES" "I" => sysconf_constant;
    sget "_SC_AVPHYS_PAGES" "I" => sysconf_constant;
    sget "_SC_MONOTONIC_CLOCK" "I" => sysconf_constant;
    sget "_SC_HOST_NAME_MAX" "I" => sysconf_constant;
    sget "O_ACCMODE" "I" => files::os_constant;
    sget "O_RDONLY" "I" => files::os_constant;
    sget "O_WRONLY" "I" => files::os_constant;
    sget "O_RDWR" "I" => files::os_constant;
    sget "O_CREAT" "I" => files::os_constant;
    sget "O_EXCL" "I" => files::os_constant;
    sget "O_TRUNC" "I" => files::os_constant;
    sget "O_APPEND" "I" => files::os_constant;
    sget "O_NONBLOCK" "I" => files::os_constant;
    sget "O_NOFOLLOW" "I" => files::os_constant;
    sget "O_CLOEXEC" "I" => files::os_constant;
    sget "F_OK" "I" => files::os_constant;
    sget "X_OK" "I" => files::os_constant;
    sget "W_OK" "I" => files::os_constant;
    sget "R_OK" "I" => files::os_constant;
    sget "SEEK_SET" "I" => files::os_constant;
    sget "SEEK_CUR" "I" => files::os_constant;
    sget "SEEK_END" "I" => files::os_constant;
    sget "S_IFMT" "I" => files::os_constant;
    sget "S_IFDIR" "I" => files::os_constant;
    sget "S_IFREG" "I" => files::os_constant;
    sget "S_IFLNK" "I" => files::os_constant;
    sget "S_IRWXU" "I" => files::os_constant;
    sget "S_IRUSR" "I" => files::os_constant;
    sget "S_IWUSR" "I" => files::os_constant;
    sget "S_IXUSR" "I" => files::os_constant;
    sget "ENOENT" "I" => files::os_constant;
    sget "EACCES" "I" => files::os_constant;
    sget "EEXIST" "I" => files::os_constant;
    sget "ENOTDIR" "I" => files::os_constant;
    sget "EISDIR" "I" => files::os_constant;
    sget "EROFS" "I" => files::os_constant;
    static "S_ISDIR" | "S_ISREG" | "S_ISLNK" "(I)Z" => files::os_mode_test;
}

impl Evaluator<'_, '_> {
    /// The environment of the process, with what `Os.setenv` and `Os.unsetenv` changed.
    pub(crate) fn environment(&self) -> Vec<(String, String)> {
        let mut env: Vec<(String, String)> = app_environment(&self.effective_package_name())
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v))
            .collect();
        for (key, value) in self.sandbox.iter().flat_map(|sb| &sb.android.env) {
            let at = env.iter().position(|(k, _)| k == key);
            match (at.and_then(|i| env.get_mut(i)), value) {
                (Some(entry), Some(value)) => entry.1.clone_from(value),
                (None, Some(value)) => env.push((key.clone(), value.clone())),
                (_, None) => env.retain(|(k, _)| k != key),
            }
        }
        env
    }

    fn env_value(&self, name: &str) -> Option<String> {
        if let Some(changed) = self
            .sandbox
            .as_ref()
            .and_then(|sb| sb.android.env.get(name))
        {
            return changed.clone();
        }
        let env = app_environment(&self.effective_package_name());
        env.into_iter().find(|(k, _)| *k == name).map(|(_, v)| v)
    }

    /// `getenv(name)`, `null` when it is not set.
    pub(crate) fn getenv(&mut self, name: &str) -> Handled {
        match self.env_value(name) {
            Some(v) => self.alloc_str(&v).map(Some),
            None => Ok(Some(EvalValue::Null)),
        }
    }
}

/// `Os.setenv(name, value, overwrite)` and `Os.unsetenv(name)`.
fn change_env(
    ev: &mut Evaluator<'_, '_>,
    _: &str,
    function: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let name = ev.read_str_req(&arg(args, 0), "environment variable name")?;
    let mut value = None;
    let mut overwrite = true;
    if function == "setenv" {
        value = Some(ev.read_str_req(&arg(args, 1), "environment variable value")?);
        overwrite = int(args, 2)? != 0;
    }
    if name.is_empty() || name.contains('=') {
        return ev.throw_errno(function, Errno::EINVAL);
    }
    if !overwrite && ev.env_value(&name).is_some() {
        return void();
    }
    match &mut ev.sandbox {
        Some(sb) => {
            sb.android.env.insert(name, value);
            void()
        }
        None => refuse(Reason::Unmodelled, "environment outside the sandbox"),
    }
}

class! {
    OS = "Landroid/system/Os;" extends "Ljava/lang/Object;" implements [];
    static "getpid" | "getppid" | "gettid" | "getuid" | "geteuid" | "getgid" | "getegid" "()I" => identity;
    static "uname" "()Landroid/system/StructUtsname;" => |ev, _, _, _, _| {
        ev.charge(1)?;
        let device = ev.policy.sandbox.device;
        ev.alloc_native(make_native(StructUtsname {
            release: device.kernel_release(),
            version: device.kernel_version(),
        }))
        .map(Some)
    };
    static "sysconf" "(I)J" => sysconf;
    static "getenv" "(Ljava/lang/String;)Ljava/lang/String;" => |ev, _, _, _, args| {
        ev.charge(1)?;
        let name = ev.read_str_req(&arg(args, 0), "Os.getenv(null)")?;
        ev.getenv(&name)
    };
    static "environ" "()[Ljava/lang/String;" => |ev, _, _, _, _| {
        let env = ev.environment();
        let lines: Vec<String> = env.iter().map(|(k, v)| format!("{k}={v}")).collect();
        let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
        ev.alloc_str_array(&lines).map(Some)
    };
    static "setenv" "(Ljava/lang/String;Ljava/lang/String;Z)V" => change_env;
    static "unsetenv" "(Ljava/lang/String;)V" => change_env;
    // What it does with files. `android_sandbox::context` has the rest.
    static "open" "(Ljava/lang/String;II)Ljava/io/FileDescriptor;" => files::os_open;
    static "read" | "write" "(Ljava/io/FileDescriptor;[BII)I" => files::os_transfer;
    static "lseek" "(Ljava/io/FileDescriptor;JI)J" => files::os_lseek;
    static "stat" | "lstat" "(Ljava/lang/String;)Landroid/system/StructStat;" => files::os_stat;
    static "fstat" "(Ljava/io/FileDescriptor;)Landroid/system/StructStat;" => files::os_stat;
    static "access" "(Ljava/lang/String;I)Z" => files::os_access;
    static "readlink" "(Ljava/lang/String;)Ljava/lang/String;" => files::os_readlink;
    static "remove" "(Ljava/lang/String;)V" => files::os_change;
    static "mkdir" | "chmod" "(Ljava/lang/String;I)V" => files::os_change;
    static "rename" "(Ljava/lang/String;Ljava/lang/String;)V" => files::os_change;
}

class! {
    PROCESS = "Landroid/os/Process;" extends "Ljava/lang/Object;" implements [];
    static "myPid" | "myPpid" | "myTid" | "myUid" "()I" => identity;
    static "getStartElapsedRealtime" | "getStartUptimeMillis" "()J" => |ev, _, _, _, _| {
        ev.charge(1)?;
        Ok(Some(EvalValue::I64(START_UPTIME_MS)))
    };
}

class! {
    USER_HANDLE = "Landroid/os/UserHandle;" extends "Ljava/lang/Object;" implements [];
    static "myUserId" "()I" => identity;
    static "getUserId" | "getAppId" "(I)I" => |ev, _, name, _, args| {
        ev.charge(1)?;
        let uid = int(args, 0)?;
        ret_int(if name == "getAppId" {
            uid % UIDS_PER_USER
        } else {
            uid.max(0) / UIDS_PER_USER
        })
    };
    static "getUid" "(II)I" => |ev, _, _, _, args| {
        ev.charge(1)?;
        let (user, app) = (int(args, 0)?, int(args, 1)?);
        ret_int(user.wrapping_mul(UIDS_PER_USER).wrapping_add(app % UIDS_PER_USER))
    };
    static "isApp" "(I)Z" => |ev, _, _, _, args| {
        ev.charge(1)?;
        // `Process.FIRST_APPLICATION_UID` to `LAST_APPLICATION_UID`.
        let uid = int(args, 0)?;
        ret_bool(uid > 0 && (10_000..=19_999).contains(&(uid % UIDS_PER_USER)))
    };
}

/// The state of an app's own `Binder`: what `attachInterface` or the constructor set.
#[derive(Debug)]
struct Binder {
    owner: EvalValue,
    descriptor: EvalValue,
}

native_object!(Binder, _s => "Landroid/os/Binder;");

fn binder_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    _: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    ev.charge(1)?;
    let binder = Binder {
        owner: EvalValue::Null,
        descriptor: arg(args, 1),
    };
    ev.init_native_obj(recv, make_native(binder))
}

class! {
    /// Outside an incoming transaction the caller is the process itself. `transact` is not
    /// modelled: it needs a `Parcel`.
    BINDER = "Landroid/os/Binder;" extends "Ljava/lang/Object;" implements ["Landroid/os/IBinder;"];
    new "()V" => binder_init;
    new "(Ljava/lang/String;)V" => binder_init;
    static "getCallingPid" | "getCallingUid" "()I" => identity;
    fn "attachInterface" "(Landroid/os/IInterface;Ljava/lang/String;)V" => |ev, _, h, _, _, args| {
        ev.charge(1)?;
        with::<Binder, _>(h, |b| {
            b.owner = arg(args, 1);
            b.descriptor = arg(args, 2);
        })?;
        void()
    };
    fn "queryLocalInterface" "(Ljava/lang/String;)Landroid/os/IInterface;" => |ev, _, h, _, _, args| {
        ev.charge(1)?;
        let (owner, descriptor) =
            with::<Binder, _>(h, |b| (b.owner.clone(), b.descriptor.clone()))?;
        let own = !descriptor.is_null() && ev.java_equals(&descriptor, &arg(args, 1))?;
        Ok(Some(if own { owner } else { EvalValue::Null }))
    };
    fn "getInterfaceDescriptor" "()Ljava/lang/String;" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        with::<Binder, _>(h, |b| b.descriptor.clone()).map(Some)
    };
    // A local binder lives as long as the process.
    fn "isBinderAlive" | "pingBinder" "()Z" => |ev, _, _, _, _, _| {
        ev.charge(1)?;
        ret_bool(true)
    };
    fn "linkToDeath" "(Landroid/os/IBinder$DeathRecipient;I)V" => |ev, _, _, _, _, _| {
        ev.charge(1)?;
        void()
    };
    fn "unlinkToDeath" "(Landroid/os/IBinder$DeathRecipient;I)Z" => |ev, _, _, _, _, _| {
        ev.charge(1)?;
        ret_bool(true)
    };
}

pub static ALL_CLASSES: &[&ClassDef] = &[
    &STRUCT_UTSNAME,
    &OS_CONSTANTS,
    &OS,
    &PROCESS,
    &USER_HANDLE,
    &BINDER,
];

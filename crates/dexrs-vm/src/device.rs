//! The phone and the app process the sandbox describes: one table per [`DeviceProfile`], the
//! process identity, the clock, and what follows from them (system properties, environment).
//!
//! `dexrs` sends these values to `runidbg`, so Java and native code read the same ones.

use std::cell::Cell;
use std::rc::Rc;

/// Process id of the app; also the thread id of its main thread.
pub const APP_PID: i32 = 10_420;
/// Process id of `zygote64`, the parent of every app process.
pub const APP_PPID: i32 = 1_000;
/// Uid of the app (`u0_a123`); its gids are the same number.
pub const APP_UID: i32 = 10_123;
/// Uids per Android user (`UserHandle.PER_USER_RANGE`).
pub const UIDS_PER_USER: i32 = 100_000;

/// Wall clock when the process starts, in Unix milliseconds (`2025-01-01T00:00:00Z`).
pub const START_WALL_MS: i64 = 1_735_689_600_000;
/// Time since boot when the process starts, in milliseconds.
pub const START_UPTIME_MS: i64 = 3_600_000;

/// Largest Java heap of an app, in MiB (`dalvik.vm.heapgrowthlimit`), of every profile.
const HEAP_GROWTH_LIMIT_MIB: i64 = 256;
/// Largest Java heap of an app with `android:largeHeap` (`dalvik.vm.heapsize`).
const HEAP_SIZE_MIB: i64 = 512;

/// `PATH` as init sets it (bionic `_PATH_DEFPATH`).
const PATH: &str = "/product/bin:/apex/com.android.runtime/bin:/apex/com.android.art/bin:/system_ext/bin:/system/bin:/system/xbin:/odm/bin:/vendor/bin:/vendor/xbin";

/// Android device whose `Build`, properties, kernel and memory the sandbox reports.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DeviceProfile {
    /// Google Pixel 8 Pro (Android 14 / API 34, default).
    #[default]
    Pixel8Pro,
    /// Google Pixel 5 (Android 13 / API 33).
    Pixel5,
    /// Samsung Galaxy S24 Ultra (Android 14 / API 34).
    S24Ultra,
    /// Xiaomi 14 (Android 14 / API 34).
    Xiaomi14,
}

/// The CPU of a phone, as `/proc/cpuinfo` and `cpufreq` show it. runidbg's `cpu_spec.rs` holds the
/// same values for native code.
#[derive(Debug)]
pub struct Cpu {
    /// `MIDR_EL1` and highest frequency in kHz of each core.
    pub cores: &'static [(u32, u32)],
    /// Twice the frequency of the generic timer in MHz.
    pub bogomips: &'static str,
    /// What the chip reports, without what the emulated CPU does not run.
    pub features: &'static str,
}

const ARM_V8_2: &str = "fp asimd evtstrm aes pmull sha1 sha2 crc32 atomics fphp asimdhp cpuid asimdrdm lrcpc dcpop \
     asimddp";
const ARM_V9_0: &str = "fp asimd evtstrm aes pmull sha1 sha2 crc32 atomics fphp asimdhp cpuid asimdrdm jscvt fcma \
     lrcpc dcpop sha3 sm3 sm4 asimddp sha512 asimdfhm ilrcpc flagm sb dcpodp flagm2 frint";

/// Four Cortex-A510, four A715 and one X3.
const TENSOR_G3: Cpu = Cpu {
    cores: &[
        (0x411f_d461, 1_704_000),
        (0x411f_d461, 1_704_000),
        (0x411f_d461, 1_704_000),
        (0x411f_d461, 1_704_000),
        (0x411f_d4d0, 2_367_000),
        (0x411f_d4d0, 2_367_000),
        (0x411f_d4d0, 2_367_000),
        (0x411f_d4d0, 2_367_000),
        (0x411f_d4e0, 2_914_000),
    ],
    bogomips: "49.15",
    features: ARM_V9_0,
};

/// Six Kryo 475 Silver, one Gold and one Prime.
const SNAPDRAGON_765G: Cpu = Cpu {
    cores: &[
        (0x51df_805e, 1_804_800),
        (0x51df_805e, 1_804_800),
        (0x51df_805e, 1_804_800),
        (0x51df_805e, 1_804_800),
        (0x51df_805e, 1_804_800),
        (0x51df_805e, 1_804_800),
        (0x51df_804e, 2_208_000),
        (0x51df_804e, 2_400_000),
    ],
    bogomips: "38.40",
    features: ARM_V8_2,
};

/// Two Cortex-A520, five A720 and one X4, which Samsung clocks higher.
const fn snapdragon_8_gen_3(prime_khz: u32) -> [(u32, u32); 8] {
    [
        (0x410f_d801, 2_265_600),
        (0x410f_d801, 2_265_600),
        (0x410f_d811, 3_148_800),
        (0x410f_d811, 3_148_800),
        (0x410f_d811, 3_148_800),
        (0x410f_d811, 2_956_800),
        (0x410f_d811, 2_956_800),
        (0x410f_d821, prime_khz),
    ]
}

const SNAPDRAGON_8_GEN_3: Cpu = Cpu {
    cores: &snapdragon_8_gen_3(3_302_400),
    bogomips: "38.40",
    features: ARM_V9_0,
};

const SNAPDRAGON_8_GEN_3_GALAXY: Cpu = Cpu {
    cores: &snapdragon_8_gen_3(3_398_400),
    bogomips: "38.40",
    features: ARM_V9_0,
};

/// One public build of one phone.
#[allow(clippy::struct_field_names, reason = "the names are those of `Build`")]
struct Device {
    preset: &'static str,
    brand: &'static str,
    manufacturer: &'static str,
    model: &'static str,
    device: &'static str,
    product: &'static str,
    board: &'static str,
    hardware: &'static str,
    platform: &'static str,
    /// `ro.soc.manufacturer` and `ro.soc.model`.
    soc: (&'static str, &'static str),
    fingerprint: &'static str,
    build_id: &'static str,
    display: &'static str,
    incremental: &'static str,
    base_os: &'static str,
    security_patch: &'static str,
    android_release: &'static str,
    sdk_int: i32,
    first_sdk_int: i32,
    build_time_secs: i64,
    build_date: &'static str,
    build_host: &'static str,
    build_user: &'static str,
    bootloader: &'static str,
    radio: &'static str,
    kernel_release: &'static str,
    kernel_version: &'static str,
    abis: &'static [&'static str],
    cpu: &'static Cpu,
    ram_kb: i64,
    screen: (u16, u16, u16),
    locale: &'static str,
    timezone: &'static str,
    /// Operator name, MCC+MNC and ISO country.
    carrier: (&'static str, &'static str, &'static str),
    serial: &'static str,
    android_id: &'static str,
    boot_id: &'static str,
}

/// `MemTotal` of a phone with 12 GB: the 8 GB below, more page descriptors and 4 GB.
const RAM_12_GB_KB: i64 = 11_881_768;
/// `MemTotal` a Pixel 8 with 8 GB reports; the kernel and the firmware keep the rest.
const RAM_8_GB_KB: i64 = 7_753_000;

// Sources: the vendor's published firmware (build.prop, names in the factory image, the
// `Linux version` string of the kernel prebuilt under the build's AOSP tag). Not published, and
// only of the right shape: the kernel's build date of `S24_ULTRA` and `XIAOMI_14`, the radio of
// `S24_ULTRA`, serial numbers, Android ids and boot ids.

const PIXEL_8_PRO: Device = Device {
    preset: "pixel8pro",
    brand: "google",
    manufacturer: "Google",
    model: "Pixel 8 Pro",
    device: "husky",
    product: "husky",
    board: "husky",
    hardware: "husky",
    platform: "zuma",
    soc: ("Google", "Tensor G3"),
    fingerprint: "google/husky/husky:14/AP2A.240805.005/12025142:user/release-keys",
    build_id: "AP2A.240805.005",
    display: "AP2A.240805.005",
    incremental: "12025142",
    base_os: "",
    security_patch: "2024-08-05",
    android_release: "14",
    sdk_int: 34,
    first_sdk_int: 34,
    build_time_secs: 1_719_515_836,
    build_date: "Thu Jun 27 19:17:16 UTC 2024",
    build_host: "r-82b05a39f2cf359a-sd9v",
    build_user: "android-build",
    bootloader: "ripcurrent-14.5-12023176",
    radio: "g5300i-240308-240517-B-11857457",
    kernel_release: "5.15.137-android14-11-gb572b1fac135-ab11919372",
    kernel_version: "#1 SMP PREEMPT Mon Jun 3 16:35:10 UTC 2024",
    abis: &["arm64-v8a"],
    cpu: &TENSOR_G3,
    ram_kb: RAM_12_GB_KB,
    screen: (1344, 2992, 480),
    locale: "en-US",
    timezone: "America/New_York",
    carrier: ("T-Mobile", "310260", "us"),
    serial: "38141FDJH00421",
    android_id: "a1b2c3d4e5f60708",
    boot_id: "7c1f5a52-8c0e-4e0b-9b1d-2f6a90d3c845",
};

const PIXEL_5: Device = Device {
    preset: "pixel5",
    brand: "google",
    manufacturer: "Google",
    model: "Pixel 5",
    device: "redfin",
    product: "redfin",
    board: "redfin",
    hardware: "redfin",
    platform: "lito",
    soc: ("QTI", "SM7250"),
    fingerprint: "google/redfin/redfin:13/TQ3A.230901.001/10750268:user/release-keys",
    build_id: "TQ3A.230901.001",
    display: "TQ3A.230901.001",
    incremental: "10750268",
    base_os: "",
    security_patch: "2023-09-01",
    android_release: "13",
    sdk_int: 33,
    first_sdk_int: 30,
    build_time_secs: 1_693_570_925,
    build_date: "Fri Sep  1 12:22:05 UTC 2023",
    build_host: "abfarm-release-rbe-64-2004-0080",
    build_user: "android-build",
    bootloader: "r3-0.5-9825705",
    radio: "g7250-00258-230518-B-10157620",
    kernel_release: "4.19.269-g8728c337137c-ab10161573",
    kernel_version: "#1 SMP PREEMPT Thu May 18 11:19:41 UTC 2023",
    abis: &["arm64-v8a", "armeabi-v7a", "armeabi"],
    cpu: &SNAPDRAGON_765G,
    ram_kb: RAM_8_GB_KB,
    screen: (1080, 2340, 440),
    locale: "en-US",
    timezone: "America/Los_Angeles",
    carrier: ("T-Mobile", "310260", "us"),
    serial: "0A121FDD400123",
    android_id: "b2c3d4e5f6070809",
    boot_id: "5b0a9c5e-3f0d-4c1e-9a57-0d8c2b7e61f4",
};

const S24_ULTRA: Device = Device {
    preset: "s24ultra",
    brand: "samsung",
    manufacturer: "samsung",
    model: "SM-S928B",
    device: "e3q",
    product: "e3qxxx",
    board: "pineapple",
    hardware: "qcom",
    platform: "pineapple",
    soc: ("QTI", "SM8650"),
    fingerprint: "samsung/e3qxxx/e3q:14/UP1A.231005.007/S928BXXS3AXFE:user/release-keys",
    build_id: "UP1A.231005.007",
    display: "UP1A.231005.007.S928BXXS3AXFE",
    incremental: "S928BXXS3AXFE",
    base_os: "samsung/e3qxxx/e3q:14/UP1A.231005.007/S928BXXU2AXEC:user/release-keys",
    security_patch: "2024-07-01",
    android_release: "14",
    sdk_int: 34,
    first_sdk_int: 34,
    build_time_secs: 1_720_083_416,
    build_date: "Thu Jul  4 17:56:56 KST 2024",
    build_host: "SWDK6607",
    build_user: "dpi",
    bootloader: "S928BXXS3AXFE",
    radio: "S928BXXS3AXFE",
    kernel_release: "6.1.25-android14-11-28243294-abS928BXXS3AXFE",
    kernel_version: "#1 SMP PREEMPT Thu Jul 4 08:39:12 UTC 2024",
    abis: &["arm64-v8a"],
    cpu: &SNAPDRAGON_8_GEN_3_GALAXY,
    ram_kb: RAM_12_GB_KB,
    screen: (1080, 2340, 450),
    locale: "en-GB",
    timezone: "Europe/London",
    carrier: ("Vodafone", "23415", "gb"),
    serial: "R5CX10ABCDE",
    android_id: "c3d4e5f60708090a",
    boot_id: "e2d4b6f0-17a3-4d59-8e42-c50b9f1a7d36",
};

const XIAOMI_14: Device = Device {
    preset: "xiaomi14",
    brand: "Xiaomi",
    manufacturer: "Xiaomi",
    model: "23127PN0CG",
    device: "houji",
    product: "houji_global",
    board: "pineapple",
    hardware: "qcom",
    platform: "pineapple",
    soc: ("QTI", "SM8650"),
    fingerprint: "Xiaomi/houji_global/houji:14/UKQ1.230804.001/V816.0.11.0.UNCMIXM:user/release-keys",
    build_id: "UKQ1.230804.001",
    display: "UKQ1.230804.001",
    incremental: "V816.0.11.0.UNCMIXM",
    base_os: "",
    security_patch: "2024-04-01",
    android_release: "14",
    sdk_int: 34,
    first_sdk_int: 34,
    build_time_secs: 1_713_844_558,
    build_date: "Tue Apr 23 03:55:58 UTC 2024",
    build_host: "pangu-build-component-system-294589-rwh31-d1q1q-ft6mt",
    build_user: "builder",
    bootloader: "unknown",
    radio: "",
    kernel_release: "6.1.25-android14-11-g9f6af9a6c2cc-ab11205628",
    kernel_version: "#1 SMP PREEMPT Fri Dec 8 09:41:27 UTC 2023",
    abis: &["arm64-v8a"],
    cpu: &SNAPDRAGON_8_GEN_3,
    ram_kb: RAM_12_GB_KB,
    screen: (1200, 2670, 480),
    locale: "en-GB",
    timezone: "Europe/London",
    carrier: ("Vodafone", "23415", "gb"),
    serial: "8a4f21c9",
    android_id: "d4e5f60708090a0b",
    boot_id: "1a93d07e-62bc-4f18-b5c4-83e7f2506d9b",
};

/// Properties the phone has not, or an untrusted app may not read (`SELinux`
/// `userdebug_or_eng_prop` and `serialno_prop`): both read as the empty string.
const HIDDEN_PROPERTIES: [&str; 6] = [
    "ro.adb.secure",
    "ro.arch",
    "ro.boot.serialno",
    "ro.debuggable",
    "ro.secure",
    "ro.serialno",
];

/// Generates the getters that read one field of the profile's table.
macro_rules! getters {
    ($($(#[$doc:meta])* $name:ident: $ty:ty;)*) => {
        $($(#[$doc])*
        #[must_use]
        pub const fn $name(self) -> $ty {
            self.table().$name
        })*
    };
}

impl DeviceProfile {
    const fn table(self) -> &'static Device {
        match self {
            Self::Pixel8Pro => &PIXEL_8_PRO,
            Self::Pixel5 => &PIXEL_5,
            Self::S24Ultra => &S24_ULTRA,
            Self::Xiaomi14 => &XIAOMI_14,
        }
    }

    /// Parses a preset name (`pixel8pro`, `pixel5`, `s24ultra`, `xiaomi14`, case-insensitive).
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        let normalized: String = name
            .chars()
            .filter(|c| !matches!(c, '_' | '-' | ' '))
            .map(|c| c.to_ascii_lowercase())
            .collect();
        match normalized.as_str() {
            "default" | "pixel8pro" | "husky" => Some(Self::Pixel8Pro),
            "pixel5" | "redfin" => Some(Self::Pixel5),
            "s24ultra" | "galaxys24ultra" | "samsungs24ultra" | "samsunggalaxys24ultra" | "e3q" => {
                Some(Self::S24Ultra)
            }
            "xiaomi14" | "houji" => Some(Self::Xiaomi14),
            _ => None,
        }
    }

    /// Canonical preset identifier string.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        self.table().preset
    }

    getters! {
        /// `android.os.Build.BRAND`.
        brand: &'static str;
        /// `android.os.Build.MANUFACTURER`.
        manufacturer: &'static str;
        /// `android.os.Build.MODEL`.
        model: &'static str;
        /// `android.os.Build.DEVICE`.
        device: &'static str;
        /// `android.os.Build.PRODUCT`.
        product: &'static str;
        /// `android.os.Build.BOARD`.
        board: &'static str;
        /// `android.os.Build.HARDWARE`.
        hardware: &'static str;
        /// `ro.board.platform`.
        platform: &'static str;
        /// `android.os.Build.FINGERPRINT`.
        fingerprint: &'static str;
        /// `android.os.Build.ID`.
        build_id: &'static str;
        /// `android.os.Build.DISPLAY`.
        display: &'static str;
        /// `android.os.Build$VERSION.INCREMENTAL`.
        incremental: &'static str;
        /// `android.os.Build$VERSION.BASE_OS`.
        base_os: &'static str;
        /// `android.os.Build$VERSION.SECURITY_PATCH`.
        security_patch: &'static str;
        /// `android.os.Build$VERSION.RELEASE`.
        android_release: &'static str;
        /// `android.os.Build$VERSION.SDK_INT`.
        sdk_int: i32;
        /// `android.os.Build.HOST`.
        build_host: &'static str;
        /// `android.os.Build.USER`.
        build_user: &'static str;
        /// `android.os.Build.BOOTLOADER`.
        bootloader: &'static str;
        /// `android.os.Build.getRadioVersion()`, empty when the phone reports none.
        radio: &'static str;
        /// `uname -r`.
        kernel_release: &'static str;
        /// `uname -v`.
        kernel_version: &'static str;
        /// CPU cores and what they say about themselves.
        cpu: &'static Cpu;
        /// `MemTotal` of `/proc/meminfo`, in KiB.
        ram_kb: i64;
        /// Language tag of the system locale.
        locale: &'static str;
        /// Id of the system time zone.
        timezone: &'static str;
        /// Serial number, which no untrusted app can read.
        serial: &'static str;
        /// Deterministic `Settings.Secure.ANDROID_ID` for this profile.
        android_id: &'static str;
        /// `/proc/sys/kernel/random/boot_id`.
        boot_id: &'static str;
    }

    /// CPU cores, all online.
    #[must_use]
    pub const fn cores(self) -> i32 {
        self.cpu().cores.len() as i32
    }

    /// `android.os.Build.SUPPORTED_ABIS`.
    #[must_use]
    pub const fn supported_abis(self) -> &'static [&'static str] {
        self.table().abis
    }

    /// `android.os.Build.TIME`.
    #[must_use]
    pub const fn build_time_ms(self) -> i64 {
        self.table().build_time_secs * 1000
    }

    /// Display width and height in pixels, and its density in dpi.
    #[must_use]
    pub const fn screen(self) -> (u16, u16, u16) {
        self.table().screen
    }

    /// Mobile operator: name, MCC+MNC and ISO country code.
    #[must_use]
    pub const fn carrier(self) -> (&'static str, &'static str, &'static str) {
        self.table().carrier
    }

    /// `MemFree` in KiB: the share of `MemTotal` runidbg reports too.
    #[must_use]
    pub const fn free_ram_kb(self) -> i64 {
        self.table().ram_kb / 32
    }

    /// `ActivityManager.MemoryInfo.availMem` in KiB: `MemFree` and `Cached`.
    #[must_use]
    pub const fn available_ram_kb(self) -> i64 {
        self.free_ram_kb() + self.table().ram_kb * 9 / 25
    }

    /// `Runtime.maxMemory()` of an app without `android:largeHeap`.
    #[must_use]
    pub const fn max_heap_bytes(self) -> i64 {
        HEAP_GROWTH_LIMIT_MIB << 20
    }

    /// `http.agent`, as `RuntimeInit` builds it.
    #[must_use]
    pub fn http_agent(self) -> String {
        let d = self.table();
        format!(
            "Dalvik/2.1.0 (Linux; U; Android {}; {} Build/{})",
            d.android_release, d.model, d.build_id
        )
    }

    /// The system properties an untrusted app can read, sorted by key.
    #[must_use]
    pub fn system_properties(self) -> Vec<(&'static str, String)> {
        let d = self.table();
        let abis = |bits64: bool| {
            let list = d.abis.iter().copied();
            let of: Vec<&str> = list.filter(|a| a.contains("64") == bits64).collect();
            of.join(",")
        };
        let (operator, mcc_mnc, country) = d.carrier;
        let zygote = if d.abis.len() > 1 {
            "zygote64_32"
        } else {
            "zygote64"
        };
        let mut p: Vec<(&'static str, String)> = [
            ("dalvik.vm.heapmaxfree", "32m"),
            ("dalvik.vm.heapminfree", "8m"),
            ("dalvik.vm.heapstartsize", "16m"),
            ("dalvik.vm.heaptargetutilization", "0.5"),
            ("gsm.operator.alpha", operator),
            ("gsm.operator.iso-country", country),
            ("gsm.operator.numeric", mcc_mnc),
            ("gsm.sim.operator.alpha", operator),
            ("gsm.sim.operator.iso-country", country),
            ("gsm.sim.operator.numeric", mcc_mnc),
            ("gsm.sim.state", "LOADED"),
            ("gsm.version.baseband", d.radio),
            ("init.svc.adbd", "stopped"),
            ("init.svc.surfaceflinger", "running"),
            ("init.svc.zygote", "running"),
            ("persist.sys.locale", d.locale),
            ("persist.sys.timezone", d.timezone),
            ("ro.allow.mock.location", "0"),
            ("ro.board.platform", d.platform),
            ("ro.boot.bootloader", d.bootloader),
            ("ro.boot.flash.locked", "1"),
            ("ro.boot.hardware", d.hardware),
            ("ro.boot.vbmeta.device_state", "locked"),
            ("ro.boot.verifiedbootstate", "green"),
            ("ro.boot.veritymode", "enforcing"),
            ("ro.bootloader", d.bootloader),
            ("ro.build.date", d.build_date),
            ("ro.build.display.id", d.display),
            ("ro.build.fingerprint", d.fingerprint),
            ("ro.build.host", d.build_host),
            ("ro.build.id", d.build_id),
            ("ro.build.tags", "release-keys"),
            ("ro.build.type", "user"),
            ("ro.build.user", d.build_user),
            ("ro.build.version.base_os", d.base_os),
            ("ro.build.version.codename", "REL"),
            ("ro.build.version.incremental", d.incremental),
            ("ro.build.version.preview_sdk", "0"),
            ("ro.build.version.release", d.android_release),
            ("ro.build.version.release_or_codename", d.android_release),
            ("ro.build.version.security_patch", d.security_patch),
            ("ro.crypto.state", "encrypted"),
            ("ro.crypto.type", "file"),
            ("ro.dalvik.vm.native.bridge", "0"),
            ("ro.hardware", d.hardware),
            ("ro.opengles.version", "196610"),
            ("ro.product.board", d.board),
            ("ro.product.brand", d.brand),
            (
                "ro.product.cpu.abi",
                d.abis.first().copied().unwrap_or_default(),
            ),
            ("ro.product.device", d.device),
            ("ro.product.locale", d.locale),
            ("ro.product.manufacturer", d.manufacturer),
            ("ro.product.model", d.model),
            ("ro.product.name", d.product),
            ("ro.product.system.brand", d.brand),
            ("ro.product.system.device", d.device),
            ("ro.product.system.manufacturer", d.manufacturer),
            ("ro.product.system.model", d.model),
            ("ro.product.system.name", d.product),
            ("ro.soc.manufacturer", d.soc.0),
            ("ro.soc.model", d.soc.1),
            ("ro.system.build.fingerprint", d.fingerprint),
            ("ro.vendor.build.fingerprint", d.fingerprint),
            ("ro.vendor.build.security_patch", d.security_patch),
            ("ro.zygote", zygote),
            ("sys.boot_completed", "1"),
        ]
        .into_iter()
        .map(|(k, v)| (k, v.to_owned()))
        .collect();
        p.extend([
            (
                "dalvik.vm.heapgrowthlimit",
                format!("{HEAP_GROWTH_LIMIT_MIB}m"),
            ),
            ("dalvik.vm.heapsize", format!("{HEAP_SIZE_MIB}m")),
            ("ro.build.date.utc", d.build_time_secs.to_string()),
            ("ro.build.version.sdk", d.sdk_int.to_string()),
            ("ro.product.cpu.abilist", d.abis.join(",")),
            ("ro.product.cpu.abilist32", abis(false)),
            ("ro.product.cpu.abilist64", abis(true)),
            ("ro.product.first_api_level", d.first_sdk_int.to_string()),
            ("ro.sf.lcd_density", d.screen.2.to_string()),
        ]);
        if !matches!(self, Self::Xiaomi14) {
            let (release, id) = (d.android_release, d.build_id);
            let build = format!("{}-user {release} {id} {}", d.product, d.incremental);
            p.push(("ro.build.description", format!("{build} release-keys")));
        }
        // Samsung sets it on phones too.
        if matches!(self, Self::S24Ultra) {
            p.push(("ro.kernel.qemu", "0".to_owned()));
        }
        p.retain(|(_, v)| !v.is_empty());
        p.sort_unstable_by_key(|(k, _)| *k);
        p
    }

    /// The value of system property `key`, `None` when the app cannot read one.
    #[must_use]
    pub fn system_property(self, key: &str) -> Option<String> {
        let mut all = self.system_properties().into_iter();
        all.find(|(k, _)| *k == key).map(|(_, v)| v)
    }

    /// [`Self::system_properties`] for the native side, with an empty value for each property
    /// that must read as absent there.
    #[must_use]
    pub fn native_properties(self) -> Vec<(&'static str, String)> {
        let mut p = self.system_properties();
        p.extend(HIDDEN_PROPERTIES.map(|k| (k, String::new())));
        p
    }
}

/// The environment of the app process of package `pkg`: what init exports, and the `TMPDIR`
/// `ActivityThread` sets. The class path variables (`BOOTCLASSPATH`, ...) are left out.
#[must_use]
pub fn app_environment(pkg: &str) -> Vec<(&'static str, String)> {
    let mut env: Vec<(&'static str, String)> = [
        ("PATH", PATH),
        ("ANDROID_BOOTLOGO", "1"),
        ("ANDROID_ROOT", "/system"),
        ("ANDROID_ASSETS", "/system/app"),
        ("ANDROID_DATA", "/data"),
        ("ANDROID_STORAGE", "/storage"),
        ("ANDROID_ART_ROOT", "/apex/com.android.art"),
        ("ANDROID_I18N_ROOT", "/apex/com.android.i18n"),
        ("ANDROID_TZDATA_ROOT", "/apex/com.android.tzdata"),
        ("EXTERNAL_STORAGE", "/sdcard"),
        ("ASEC_MOUNTPOINT", "/mnt/asec"),
        ("DOWNLOAD_CACHE", "/data/cache"),
    ]
    .into_iter()
    .map(|(k, v)| (k, v.to_owned()))
    .collect();
    env.push(("TMPDIR", format!("/data/user/0/{pkg}/cache")));
    env
}

/// The clock of the emulated process. It is virtual: it moves when something reads it or sleeps.
///
/// Clones share one clock. A native bridge holds a clone, so time that passes in native code
/// passes in Java too.
#[derive(Clone, Debug)]
pub struct VmClock(Rc<Cell<i64>>);

impl Default for VmClock {
    fn default() -> Self {
        Self::new()
    }
}

impl VmClock {
    /// A clock at the start of the process.
    #[must_use]
    pub fn new() -> Self {
        Self(Rc::new(Cell::new(0)))
    }

    /// Milliseconds since the process started.
    #[must_use]
    pub fn elapsed_ms(&self) -> i64 {
        self.0.get()
    }

    /// `System.currentTimeMillis()`.
    #[must_use]
    pub fn wall_ms(&self) -> i64 {
        START_WALL_MS.saturating_add(self.elapsed_ms())
    }

    /// `SystemClock.elapsedRealtime()` and `uptimeMillis()`: the phone never slept.
    #[must_use]
    pub fn uptime_ms(&self) -> i64 {
        START_UPTIME_MS.saturating_add(self.elapsed_ms())
    }

    /// Moves the clock forward by `ms`; a negative `ms` does nothing.
    pub fn advance_ms(&self, ms: i64) {
        self.0.set(self.elapsed_ms().saturating_add(ms.max(0)));
    }

    /// Moves the clock forward until neither time lies before the given one.
    pub fn catch_up(&self, wall_ms: i64, uptime_ms: i64) {
        let behind = wall_ms
            .saturating_sub(self.wall_ms())
            .max(uptime_ms.saturating_sub(self.uptime_ms()));
        self.advance_ms(behind);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_are_consistent() {
        for (input, expected) in [
            ("pixel8pro", DeviceProfile::Pixel8Pro),
            ("Pixel_8_Pro", DeviceProfile::Pixel8Pro),
            ("pixel5", DeviceProfile::Pixel5),
            ("s24ultra", DeviceProfile::S24Ultra),
            ("galaxy-s24-ultra", DeviceProfile::S24Ultra),
            ("xiaomi14", DeviceProfile::Xiaomi14),
        ] {
            assert_eq!(DeviceProfile::from_name(input), Some(expected));
            assert_eq!(DeviceProfile::from_name(expected.as_str()), Some(expected));
            let d = expected.table();
            // `Build.FINGERPRINT` is made of the other values.
            assert_eq!(
                d.fingerprint,
                format!(
                    "{}/{}/{}:{}/{}/{}:user/release-keys",
                    d.brand, d.product, d.device, d.android_release, d.build_id, d.incremental
                )
            );
            assert!(expected.build_time_ms() < START_WALL_MS);
            assert_eq!(d.android_id.len(), 16);
            assert_eq!(d.abis.first(), Some(&"arm64-v8a"));
            let p = expected.system_properties();
            assert!(
                p.windows(2).all(|w| w[0].0 < w[1].0),
                "sorted, no key twice"
            );
            assert!(
                HIDDEN_PROPERTIES
                    .iter()
                    .all(|h| p.iter().all(|(k, _)| k != h))
            );
        }
        assert_eq!(DeviceProfile::from_name("unknown_phone"), None);
    }

    #[test]
    fn a_shared_clock_never_runs_backwards() {
        let java = VmClock::new();
        let native = java.clone();
        native.catch_up(START_WALL_MS + 5_000, START_UPTIME_MS);
        assert_eq!(java.uptime_ms(), START_UPTIME_MS + 5_000);
        native.catch_up(START_WALL_MS, START_UPTIME_MS);
        java.advance_ms(-1);
        assert_eq!(java.wall_ms(), START_WALL_MS + 5_000);
    }
}

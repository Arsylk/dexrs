//! `javax.crypto`: `Cipher`, `Mac`, key and parameter specifications, `SecretKeyFactory` and
//! `KeyGenerator`, over `jdk::cipher`. Results, buffering and exceptions are those of
//! the providers Android installs (Conscrypt for AES and RC4, Bouncy Castle for DES). An
//! algorithm this module does not have goes to the JDK helper session, when the run has one.

use super::builtins::make_native;
use super::support::{Handled, IAE, IO_EXCEPTION, ISE, NPE, arg, int, range, ret_int, void, with};
use super::{ClassDef, NativeHandle, NativeObject};
use crate::eval::Evaluator;
use crate::jdk::cipher::{BlockAlg, BlockCipher, FinalError, Mode, Rc4, hmac, pbkdf2};
use crate::jdk::digest::digest;
use crate::refusal::{EvalResult, Reason, refuse};
use crate::value::{DigestAlg, EvalValue, ObjId};
use dexrs_plugin::{BuildStep, MemberRef, WireArray, WireValue};

const NO_ALGORITHM: &str = "Ljava/security/NoSuchAlgorithmException;";
const INVALID_KEY: &str = "Ljava/security/InvalidKeyException;";
const INVALID_PARAMS: &str = "Ljava/security/InvalidAlgorithmParameterException;";
const INVALID_KEY_SPEC: &str = "Ljava/security/spec/InvalidKeySpecException;";
const BAD_PADDING: &str = "Ljavax/crypto/BadPaddingException;";
const BLOCK_SIZE: &str = "Ljavax/crypto/IllegalBlockSizeException;";
const SHORT_BUFFER: &str = "Ljavax/crypto/ShortBufferException;";

// ---------------------------------------------------------------------------
// Key and parameter specifications
// ---------------------------------------------------------------------------

/// `SecretKeySpec`, which the factories return as well.
#[derive(Debug)]
pub struct KeySpec {
    key: Vec<u8>,
    alg: String,
}

fn string_wire(s: &str) -> WireValue {
    WireValue::String(s.encode_utf16().collect::<Vec<u16>>().into_boxed_slice())
}

fn bytes_wire(b: &[u8]) -> WireValue {
    WireValue::Array(WireArray::Byte(b.iter().map(|&b| b as i8).collect()))
}

/// The recipe `new class(args)`.
fn built(class: &'static str, desc: &str, args: Vec<WireValue>) -> WireValue {
    WireValue::Object {
        ty: class.into(),
        build: vec![BuildStep {
            member: MemberRef::new(class, "<init>", desc),
            args,
        }],
    }
}

impl KeySpec {
    fn hash(&self) -> i32 {
        let sum = self.key.iter().enumerate().fold(0i32, |h, (i, &b)| {
            h.wrapping_add(i32::from(b as i8).wrapping_mul(i as i32))
        });
        let name = if self.alg.eq_ignore_ascii_case("TripleDES") {
            "desede".to_owned()
        } else {
            self.alg.to_ascii_lowercase()
        };
        sum ^ crate::jdk::java_hash(&name.encode_utf16().collect::<Vec<u16>>())
    }
}

native_object!(KeySpec, _s => "Ljavax/crypto/spec/SecretKeySpec;",
    fn java_equals(&self, other: &dyn NativeObject) -> Option<bool> {
        Some(other.as_any().downcast_ref::<Self>().is_some_and(|o| {
            o.key == self.key && o.alg.eq_ignore_ascii_case(&self.alg)
        }))
    }
    fn java_hash_code(&self) -> Option<i32> {
        Some(self.hash())
    }
    fn session_recipe(&self) -> Option<WireValue> {
        Some(built(
            "Ljavax/crypto/spec/SecretKeySpec;",
            "([BLjava/lang/String;)V",
            vec![bytes_wire(&self.key), string_wire(&self.alg)],
        ))
    }
);

fn new_key(ev: &mut Evaluator<'_, '_>, key: Vec<u8>, alg: &str) -> EvalResult<EvalValue> {
    ev.charge(key.len() as u64)?;
    ev.alloc_native(make_native(KeySpec {
        key,
        alg: alg.to_owned(),
    }))
}

fn key_spec_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    ev.charge(1)?;
    let ranged = desc == "([BIILjava/lang/String;)V";
    let (b, name) = (arg(args, 1), arg(args, if ranged { 4 } else { 2 }));
    if b.is_null() || name.is_null() {
        return ev.throw_java(IAE, Some("Missing argument"));
    }
    let all = ev.bytes_of(&b)?;
    if all.is_empty() {
        return ev.throw_java(IAE, Some("Empty key"));
    }
    let key = if ranged {
        let (off, len) = (int(args, 2)?, int(args, 3)?);
        if off < 0 || len < 0 {
            let msg = if len < 0 {
                "len is negative"
            } else {
                "off is negative"
            };
            return ev.throw_java("Ljava/lang/ArrayIndexOutOfBoundsException;", Some(msg));
        }
        match range(off, len, all.len()) {
            Some(r) => all.get(r).unwrap_or(&[]).to_vec(),
            None => {
                return ev.throw_java(IAE, Some("Invalid offset/length combination"));
            }
        }
    } else {
        all
    };
    let alg = ev.read_str_req(&name, "SecretKeySpec algorithm")?;
    ev.init_native_obj(recv, make_native(KeySpec { key, alg }))
}

fn key_spec_get(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    if name == "getFormat" {
        return ev.alloc_str("RAW").map(Some);
    }
    let (key, alg) = with::<KeySpec, _>(h, |k| (k.key.clone(), k.alg.clone()))?;
    if name == "getAlgorithm" {
        ev.alloc_str(&alg).map(Some)
    } else {
        ev.new_bytes(&key).map(Some)
    }
}

class! {
    SECRET_KEY_SPEC = "Ljavax/crypto/spec/SecretKeySpec;" extends "Ljava/lang/Object;"
        implements ["Ljavax/crypto/SecretKey;", "Ljava/security/Key;",
            "Ljava/security/spec/KeySpec;", "Ljava/io/Serializable;"];
    new "([BLjava/lang/String;)V" => key_spec_init;
    new "([BIILjava/lang/String;)V" => key_spec_init;
    fn "getAlgorithm" | "getFormat" "()Ljava/lang/String;" => key_spec_get;
    fn "getEncoded" "()[B" => key_spec_get;
}

/// `IvParameterSpec`, `GCMParameterSpec` (with its tag length in bits), `DESKeySpec` and
/// `DESedeKeySpec`: a class around one byte array.
#[derive(Debug)]
pub struct BytesSpec {
    class: &'static str,
    bytes: Vec<u8>,
    tag_bits: i32,
}

native_object!(BytesSpec, s => s.class,
    fn session_recipe(&self) -> Option<WireValue> {
        Some(if self.class == GCM_SPEC {
            let args = vec![WireValue::Int(self.tag_bits), bytes_wire(&self.bytes)];
            built(self.class, "(I[B)V", args)
        } else {
            built(self.class, "([B)V", vec![bytes_wire(&self.bytes)])
        })
    }
);

const IV_SPEC: &str = "Ljavax/crypto/spec/IvParameterSpec;";
const GCM_SPEC: &str = "Ljavax/crypto/spec/GCMParameterSpec;";

fn spec(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    class: &'static str,
    bytes: Vec<u8>,
    tag_bits: i32,
) -> EvalResult<()> {
    ev.charge(1)?;
    ev.init_native_obj(
        recv,
        make_native(BytesSpec {
            class,
            bytes,
            tag_bits,
        }),
    )
}

fn spec_bytes(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let b = with::<BytesSpec, _>(h, |s| s.bytes.clone())?;
    ev.new_bytes(&b).map(Some)
}

fn iv_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    let b = arg(args, 1);
    if b.is_null() {
        return if desc == "([B)V" {
            ev.throw_java(NPE, None)
        } else {
            ev.throw_java(IAE, Some("IV missing"))
        };
    }
    let all = ev.bytes_of(&b)?;
    let iv = if desc == "([B)V" {
        all
    } else if let Some(r) = range(int(args, 2)?, int(args, 3)?, all.len()) {
        all.get(r).unwrap_or(&[]).to_vec()
    } else {
        let msg = "IV buffer too short for given offset/length combination";
        return ev.throw_java(IAE, Some(msg));
    };
    spec(ev, recv, IV_SPEC, iv, 0)
}

class! {
    IV_PARAMETER_SPEC = "Ljavax/crypto/spec/IvParameterSpec;" extends "Ljava/lang/Object;"
        implements ["Ljava/security/spec/AlgorithmParameterSpec;"];
    new "([B)V" => iv_init;
    new "([BII)V" => iv_init;
    fn "getIV" "()[B" => spec_bytes;
}

fn gcm_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    let (bits, b) = (int(args, 1)?, arg(args, 2));
    if b.is_null() {
        return ev.throw_java(IAE, Some("src array is null"));
    }
    if bits < 0 {
        return ev.throw_java(IAE, Some("Length argument is negative"));
    }
    let all = ev.bytes_of(&b)?;
    let iv = if desc == "(I[B)V" {
        all
    } else if let Some(r) = range(int(args, 3)?, int(args, 4)?, all.len()) {
        all.get(r).unwrap_or(&[]).to_vec()
    } else {
        let msg = "Invalid buffer arguments";
        return ev.throw_java(IAE, Some(msg));
    };
    spec(ev, recv, GCM_SPEC, iv, bits)
}

class! {
    GCM_PARAMETER_SPEC = "Ljavax/crypto/spec/GCMParameterSpec;" extends "Ljava/lang/Object;"
        implements ["Ljava/security/spec/AlgorithmParameterSpec;"];
    new "(I[B)V" => gcm_init;
    new "(I[BII)V" => gcm_init;
    fn "getIV" "()[B" => spec_bytes;
    fn "getTLen" "()I" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        ret_int(with::<BytesSpec, _>(h, |s| s.tag_bits)?)
    };
}

fn des_spec_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
    class: &'static str,
    len: usize,
) -> EvalResult<()> {
    let all = ev.bytes_of(&arg(args, 1))?;
    let from = if desc == "([BI)V" { int(args, 2)? } else { 0 };
    let from = usize::try_from(from).unwrap_or(usize::MAX);
    match all.get(from..).and_then(|k| k.get(..len)) {
        Some(k) => spec(ev, recv, class, k.to_vec(), 0),
        None => ev.throw_java(INVALID_KEY, Some("Wrong key size")),
    }
}

class! {
    DES_KEY_SPEC = "Ljavax/crypto/spec/DESKeySpec;" extends "Ljava/lang/Object;"
        implements ["Ljava/security/spec/KeySpec;"];
    new "([B)V" => |ev, recv, desc, args| {
        des_spec_init(ev, recv, desc, args, "Ljavax/crypto/spec/DESKeySpec;", 8)
    };
    new "([BI)V" => |ev, recv, desc, args| {
        des_spec_init(ev, recv, desc, args, "Ljavax/crypto/spec/DESKeySpec;", 8)
    };
    fn "getKey" "()[B" => spec_bytes;
}

class! {
    DESEDE_KEY_SPEC = "Ljavax/crypto/spec/DESedeKeySpec;" extends "Ljava/lang/Object;"
        implements ["Ljava/security/spec/KeySpec;"];
    new "([B)V" => |ev, recv, desc, args| {
        des_spec_init(ev, recv, desc, args, "Ljavax/crypto/spec/DESedeKeySpec;", 24)
    };
    new "([BI)V" => |ev, recv, desc, args| {
        des_spec_init(ev, recv, desc, args, "Ljavax/crypto/spec/DESedeKeySpec;", 24)
    };
    fn "getKey" "()[B" => spec_bytes;
}

/// `PBEKeySpec`.
#[derive(Debug)]
pub struct PbeSpec {
    password: Option<Vec<u16>>,
    salt: Option<Vec<u8>>,
    rounds: i32,
    bits: i32,
}

native_object!(PbeSpec, _s => "Ljavax/crypto/spec/PBEKeySpec;");

fn pbe_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    desc: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    ev.charge(1)?;
    let p = arg(args, 1);
    let password = if p.is_null() {
        Vec::new()
    } else {
        let n = ev.array_len(&p)? as i32;
        ev.chars_at(&p, 0, n)?
    };
    let mut s = PbeSpec {
        password: Some(password),
        salt: None,
        rounds: 0,
        bits: 0,
    };
    if desc != "([C)V" {
        let salt = arg(args, 2);
        if salt.is_null() {
            return ev.throw_java(NPE, Some("the salt parameter must be non-null"));
        }
        let salt = ev.bytes_of(&salt)?;
        s.rounds = int(args, 3)?;
        if salt.is_empty() {
            return ev.throw_java(IAE, Some("the salt parameter must not be empty"));
        }
        if s.rounds <= 0 {
            return ev.throw_java(IAE, Some("invalid iterationCount value"));
        }
        s.salt = Some(salt);
        if desc == "([C[BII)V" {
            s.bits = int(args, 4)?;
            if s.bits <= 0 {
                return ev.throw_java(IAE, Some("invalid keyLength value"));
            }
        }
    }
    ev.init_native_obj(recv, make_native(s))
}

class! {
    PBE_KEY_SPEC = "Ljavax/crypto/spec/PBEKeySpec;" extends "Ljava/lang/Object;"
        implements ["Ljava/security/spec/KeySpec;"];
    new "([C)V" => pbe_init;
    new "([C[BI)V" => pbe_init;
    new "([C[BII)V" => pbe_init;
    fn "getSalt" "()[B" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        match with::<PbeSpec, _>(h, |s| s.salt.clone())? {
            Some(s) => ev.new_bytes(&s).map(Some),
            None => Ok(Some(EvalValue::Null)),
        }
    };
    fn "getIterationCount" "()I" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        ret_int(with::<PbeSpec, _>(h, |s| s.rounds)?)
    };
    fn "getKeyLength" "()I" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        ret_int(with::<PbeSpec, _>(h, |s| s.bits)?)
    };
    fn "clearPassword" "()V" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        with::<PbeSpec, _>(h, |s| s.password = None)?;
        void()
    };
}

/// The bytes of a `Key`: a modelled one's, or what its `getEncoded()` returns.
fn key_bytes(ev: &mut Evaluator<'_, '_>, key: &EvalValue) -> EvalResult<Vec<u8>> {
    if key.is_null() {
        return ev.throw_java(INVALID_KEY, Some("key == null"));
    }
    if let Some(h) = ev.native_of::<KeySpec>(key) {
        return with::<KeySpec, _>(&h, |k| k.key.clone());
    }
    let encoded = ev
        .java_call(key, "getEncoded", "()[B", &[])?
        .unwrap_or(EvalValue::Null);
    if encoded.is_null() {
        return ev.throw_java(INVALID_KEY, Some("key.getEncoded() == null"));
    }
    ev.bytes_of(&encoded)
}

/// `n` bytes of `random` (a new `SecureRandom` when `null`).
fn random_bytes(ev: &mut Evaluator<'_, '_>, random: &EvalValue, n: usize) -> EvalResult<Vec<u8>> {
    let random = if random.is_null() {
        ev.java_new("Ljava/security/SecureRandom;", "()V", &[])?
    } else {
        random.clone()
    };
    let buf = ev.new_bytes(&vec![0; n])?;
    ev.java_call(&random, "nextBytes", "([B)V", std::slice::from_ref(&buf))?;
    ev.bytes_of(&buf)
}

// ---------------------------------------------------------------------------
// Cipher
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Alg {
    Block(BlockAlg, Mode, bool),
    Rc4,
}

#[derive(Debug)]
enum Op {
    Block(BlockCipher),
    Rc4(Rc4, Vec<u8>),
}

#[derive(Debug)]
pub struct Cipher {
    /// The transformation `getInstance` was given.
    name: String,
    alg: Alg,
    /// `ENCRYPT_MODE` (1), `DECRYPT_MODE` (2), `WRAP_MODE` (3), `UNWRAP_MODE` (4), or 0.
    op_mode: i32,
    op: Option<Op>,
    /// The key and IV of the last GCM encryption, which may not be used again.
    last_gcm: Option<(Vec<u8>, Vec<u8>)>,
    spent: bool,
}

native_object!(Cipher, _s => "Ljavax/crypto/Cipher;");

/// The algorithm of a transformation: `Ok(None)` when it is well formed but not modelled here.
fn parse_transformation(t: &str) -> Result<Option<Alg>, ()> {
    let parts: Vec<&str> = t.split('/').map(str::trim).collect();
    let (name, mode, pad) = match *parts.as_slice() {
        [name] if !name.is_empty() => (name, "ECB", "PKCS5PADDING"),
        [name, mode, pad] if !name.is_empty() => (name, mode, pad),
        _ => return Err(()),
    };
    let block = match name.to_ascii_uppercase().as_str() {
        "AES" => BlockAlg::Aes,
        "DES" => BlockAlg::Des,
        "DESEDE" | "TRIPLEDES" => BlockAlg::DesEde,
        "RC4" | "ARC4" | "ARCFOUR" => {
            let plain = matches!(mode.to_ascii_uppercase().as_str(), "ECB" | "NONE")
                && (parts.len() == 1 || pad.eq_ignore_ascii_case("NoPadding"));
            return Ok(plain.then_some(Alg::Rc4));
        }
        _ => return Ok(None),
    };
    let mode = match mode.to_ascii_uppercase().as_str() {
        "ECB" => Mode::Ecb,
        "CBC" => Mode::Cbc,
        "CTR" => Mode::Ctr,
        "CFB" | "CFB128" if block == BlockAlg::Aes => Mode::Cfb,
        "CFB" | "CFB64" if block != BlockAlg::Aes => Mode::Cfb,
        "OFB" | "OFB128" if block == BlockAlg::Aes => Mode::Ofb,
        "OFB" | "OFB64" if block != BlockAlg::Aes => Mode::Ofb,
        "GCM" if block == BlockAlg::Aes => Mode::Gcm,
        _ => return Ok(None),
    };
    let padding = match pad.to_ascii_uppercase().as_str() {
        "NOPADDING" => false,
        "PKCS5PADDING" | "PKCS7PADDING" => true,
        _ => return Ok(None),
    };
    // Bouncy Castle pads the stream modes too; GCM ignores the name.
    if padding && matches!(mode, Mode::Ctr | Mode::Cfb | Mode::Ofb) {
        return Ok(None);
    }
    Ok(Some(Alg::Block(block, mode, padding)))
}

fn cipher_get_instance(
    ev: &mut Evaluator<'_, '_>,
    class: &str,
    member: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let t = ev.read_str_opt(&arg(args, 0))?.unwrap_or_default();
    match parse_transformation(&t) {
        Err(()) => {
            let msg = if t.is_empty() {
                "Null or empty transformation".to_owned()
            } else {
                format!("Invalid transformation format:{t}")
            };
            ev.throw_java(NO_ALGORITHM, Some(&msg))
        }
        Ok(None) => ev.session_member(class, member, desc, args),
        Ok(Some(alg)) => ev
            .alloc_native(make_native(Cipher {
                name: t,
                alg,
                op_mode: 0,
                op: None,
                last_gcm: None,
                spent: false,
            }))
            .map(Some),
    }
}

fn mode_name(m: Mode) -> &'static str {
    match m {
        Mode::Ecb => "ECB",
        Mode::Cbc => "CBC",
        Mode::Ctr => "CTR",
        Mode::Cfb => "CFB",
        Mode::Ofb => "OFB",
        Mode::Gcm => "GCM",
    }
}

fn cipher_init(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let op_mode = int(args, 1)?;
    if !(1..=4).contains(&op_mode) {
        let msg = "Invalid operation mode";
        return ev.throw_java("Ljava/security/InvalidParameterException;", Some(msg));
    }
    let encrypt = op_mode % 2 == 1;
    let key = key_bytes(ev, &arg(args, 2))?;
    let has_params = desc.contains("AlgorithmParameterSpec;");
    let params = if has_params {
        arg(args, 3)
    } else {
        EvalValue::Null
    };
    let random = if desc.contains("SecureRandom;") {
        arg(args, if has_params { 4 } else { 3 })
    } else {
        EvalValue::Null
    };
    let alg = with::<Cipher, _>(h, |c| c.alg)?;
    let op = match alg {
        Alg::Rc4 => {
            if let Some(k) = Rc4::new(&key) {
                Op::Rc4(k, key.clone())
            } else {
                let msg = format!("Unsupported key size: {} bytes", key.len());
                return ev.throw_java(INVALID_KEY, Some(&msg));
            }
        }
        Alg::Block(block, mode, padding) => {
            let (iv, tag) = cipher_iv(ev, &params, &random, block, mode, encrypt)?;
            if mode == Mode::Gcm && encrypt {
                let again = with::<Cipher, _>(h, |c| {
                    let pair = Some((key.clone(), iv.clone()));
                    std::mem::replace(&mut c.last_gcm, pair.clone()) == pair
                })?;
                if again {
                    let msg = "When using AEAD key and IV must not be re-used";
                    return ev.throw_java(INVALID_PARAMS, Some(msg));
                }
            }
            if let Some(c) = BlockCipher::new(block, mode, padding, encrypt, &key, &iv, tag) {
                Op::Block(c)
            } else {
                let msg = format!("Unsupported key size: {} bytes", key.len());
                return ev.throw_java(INVALID_KEY, Some(&msg));
            }
        }
    };
    with::<Cipher, _>(h, |c| {
        c.op_mode = op_mode;
        c.op = Some(op);
        c.spent = false;
    })?;
    void()
}

/// The IV and GCM tag length (bytes) the parameters give, a random IV for an encryption
/// without them.
fn cipher_iv(
    ev: &mut Evaluator<'_, '_>,
    params: &EvalValue,
    random: &EvalValue,
    block: BlockAlg,
    mode: Mode,
    encrypt: bool,
) -> EvalResult<(Vec<u8>, usize)> {
    let want = match mode {
        Mode::Ecb => 0,
        Mode::Gcm => 12,
        _ => block.block(),
    };
    if params.is_null() {
        if want == 0 {
            return Ok((Vec::new(), 0));
        }
        if !encrypt {
            return ev.throw_java(INVALID_KEY, Some("no IV set when one expected"));
        }
        return Ok((random_bytes(ev, random, want)?, 16));
    }
    let Some(h) = ev.native_of::<BytesSpec>(params) else {
        return refuse(Reason::Unmodelled, "Cipher parameter specification");
    };
    let (class, iv, bits) = with::<BytesSpec, _>(&h, |s| (s.class, s.bytes.clone(), s.tag_bits))?;
    match (class, mode) {
        (IV_SPEC, Mode::Ecb) => ev.throw_java(INVALID_PARAMS, Some("ECB mode does not use an IV")),
        (IV_SPEC | GCM_SPEC, Mode::Gcm) => {
            let bits = if class == GCM_SPEC { bits } else { 128 };
            if bits % 8 != 0 || !(1..=128).contains(&bits) {
                let msg = format!("Tag length must be a multiple of 8; was {bits}");
                return ev.throw_java(INVALID_PARAMS, Some(&msg));
            }
            if iv.is_empty() {
                let msg = "Expected IV length of 12 but was 0";
                return ev.throw_java(INVALID_PARAMS, Some(msg));
            }
            Ok((iv, bits as usize / 8))
        }
        (IV_SPEC, _) if iv.len() == want => Ok((iv, 0)),
        (IV_SPEC, _) => {
            let msg = format!("expected IV length of {want} but was {}", iv.len());
            ev.throw_java(INVALID_PARAMS, Some(&msg))
        }
        _ => {
            let msg = format!("unknown param type for {} mode", mode_name(mode));
            ev.throw_java(INVALID_PARAMS, Some(&msg))
        }
    }
}

fn cipher_ready(ev: &mut Evaluator<'_, '_>, h: &NativeHandle) -> EvalResult<()> {
    ev.charge(1)?;
    let (ready, spent) = with::<Cipher, _>(h, |c| (c.op.is_some(), c.spent))?;
    if !ready {
        return ev.throw_java(ISE, Some("Cipher not initialized"));
    }
    if spent {
        return ev.throw_java(
            ISE,
            Some("Cipher must be initialized with a new key and IV"),
        );
    }
    Ok(())
}

fn run_update(ev: &mut Evaluator<'_, '_>, h: &NativeHandle, b: &[u8]) -> EvalResult<Vec<u8>> {
    cipher_ready(ev, h)?;
    ev.charge(b.len() as u64)?;
    with::<Cipher, _>(h, |c| match &mut c.op {
        Some(Op::Block(k)) => k.update(b),
        Some(Op::Rc4(k, _)) => k.apply(b),
        None => Vec::new(),
    })
}

fn run_final(ev: &mut Evaluator<'_, '_>, h: &NativeHandle, b: &[u8]) -> EvalResult<Vec<u8>> {
    cipher_ready(ev, h)?;
    ev.charge(b.len() as u64)?;
    let (out, alg) = with::<Cipher, _>(h, |c| {
        let out = match &mut c.op {
            Some(Op::Block(k)) => k.finish(b),
            Some(Op::Rc4(k, key)) => {
                let out = k.apply(b);
                if let Some(fresh) = Rc4::new(key) {
                    *k = fresh;
                }
                Ok(out)
            }
            None => Ok(Vec::new()),
        };
        // A GCM key and nonce pair seals one message.
        c.spent = matches!(c.alg, Alg::Block(_, Mode::Gcm, _)) && c.op_mode % 2 == 1;
        (out, c.alg)
    })?;
    let bc = matches!(alg, Alg::Block(BlockAlg::Des, ..));
    let (class, msg) = match out {
        Ok(out) => {
            ev.charge(out.len() as u64)?;
            return Ok(out);
        }
        Err(FinalError::BadPadding) if bc => (BAD_PADDING, "pad block corrupted"),
        Err(FinalError::BadPadding) => (
            BAD_PADDING,
            "error:1e000065:Cipher functions:OPENSSL_internal:BAD_DECRYPT",
        ),
        Err(FinalError::NotAligned) if bc => (BLOCK_SIZE, "data not block size aligned"),
        Err(FinalError::NotAligned) => (
            BLOCK_SIZE,
            "error:1e00006a:Cipher functions:OPENSSL_internal:DATA_NOT_MULTIPLE_OF_BLOCK_LENGTH",
        ),
        Err(FinalError::WrongFinalLength) if bc => {
            (BLOCK_SIZE, "last block incomplete in decryption")
        }
        Err(FinalError::WrongFinalLength) => (
            BLOCK_SIZE,
            "error:1e00007b:Cipher functions:OPENSSL_internal:WRONG_FINAL_BLOCK_LENGTH",
        ),
        Err(FinalError::BadTag) => (
            "Ljavax/crypto/AEADBadTagException;",
            "error:1e000065:Cipher functions:OPENSSL_internal:BAD_DECRYPT",
        ),
    };
    ev.throw_java(class, Some(msg))
}

/// The input range of an `update` or `doFinal` overload whose first argument is the input.
fn cipher_input(ev: &mut Evaluator<'_, '_>, desc: &str, args: &[EvalValue]) -> EvalResult<Vec<u8>> {
    let b = arg(args, 1);
    if b.is_null() {
        return ev.throw_java(IAE, Some("Null input buffer"));
    }
    if desc.starts_with("([B)") {
        return ev.bytes_of(&b);
    }
    let total = ev.array_len(&b)?;
    let (off, len) = (int(args, 2)?, int(args, 3)?);
    if range(off, len, total).is_none() {
        return ev.throw_java(IAE, Some("Bad arguments"));
    }
    ev.bytes_at(&b, off, len)
}

/// Stores a result in the caller's buffer, as the overloads returning `int` do.
fn store_output(ev: &mut Evaluator<'_, '_>, out: &EvalValue, off: i32, data: &[u8]) -> Handled {
    let total = ev.array_len(out)?;
    if off < 0 {
        return ev.throw_java(IAE, Some("Negative output offset"));
    }
    if range(off, data.len() as i32, total).is_none() {
        let msg = format!("output buffer too small during write: {}", data.len());
        return ev.throw_java(SHORT_BUFFER, Some(&msg));
    }
    ev.store_bytes(out, off as usize, data)?;
    ret_int(data.len() as i32)
}

fn cipher_update_call(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    cipher_ready(ev, h)?;
    let input = cipher_input(ev, desc, args)?;
    let to_buffer = desc.ends_with(")I");
    if input.is_empty() {
        return if to_buffer {
            ret_int(0)
        } else {
            Ok(Some(EvalValue::Null))
        };
    }
    let out = run_update(ev, h, &input)?;
    if to_buffer {
        let off = if desc == "([BII[BI)I" {
            int(args, 5)?
        } else {
            0
        };
        return store_output(ev, &arg(args, 4), off, &out);
    }
    // Conscrypt returns an empty array where Bouncy Castle returns null.
    let bc = with::<Cipher, _>(h, |c| {
        matches!(
            c.alg,
            Alg::Block(BlockAlg::Des, ..) | Alg::Block(BlockAlg::DesEde, Mode::Ecb, _)
        )
    })?;
    if out.is_empty() && bc {
        return Ok(Some(EvalValue::Null));
    }
    ev.new_bytes(&out).map(Some)
}

fn cipher_final_call(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    cipher_ready(ev, h)?;
    let (input, target) = match desc {
        "()[B" => (Vec::new(), None),
        // doFinal(byte[] output, int outputOffset)
        "([BI)I" => (Vec::new(), Some((arg(args, 1), int(args, 2)?))),
        "([BII[B)I" => (cipher_input(ev, desc, args)?, Some((arg(args, 4), 0))),
        "([BII[BI)I" => (
            cipher_input(ev, desc, args)?,
            Some((arg(args, 4), int(args, 5)?)),
        ),
        _ => (cipher_input(ev, desc, args)?, None),
    };
    let out = run_final(ev, h, &input)?;
    match target {
        Some((buf, off)) => store_output(ev, &buf, off, &out),
        None => ev.new_bytes(&out).map(Some),
    }
}

fn cipher_query(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    if name == "getAlgorithm" {
        let t = with::<Cipher, _>(h, |c| c.name.clone())?;
        return ev.alloc_str(&t).map(Some);
    }
    if name == "getIV" {
        let iv = with::<Cipher, _>(h, |c| match &c.op {
            Some(Op::Block(k)) if !k.iv().is_empty() => Some(k.iv().to_vec()),
            _ => None,
        })?;
        return match iv {
            Some(iv) => ev.new_bytes(&iv).map(Some),
            None => Ok(Some(EvalValue::Null)),
        };
    }
    let alg = with::<Cipher, _>(h, |c| c.alg)?;
    let bs = match alg {
        Alg::Block(b, ..) => b.block(),
        Alg::Rc4 => 0,
    };
    if name == "getBlockSize" {
        return ret_int(bs as i32);
    }
    // getOutputSize
    cipher_ready(ev, h)?;
    let n = int(args, 1)?;
    if n < 0 {
        return ev.throw_java(
            IAE,
            Some("Input size must be equal to or greater than zero"),
        );
    }
    let (held, encrypt) = with::<Cipher, _>(h, |c| match &c.op {
        Some(Op::Block(k)) => (k.buffered(), c.op_mode % 2 == 1),
        _ => (0, true),
    })?;
    let total = n as usize + held;
    ret_int(match alg {
        Alg::Block(_, Mode::Gcm, _) => {
            if encrypt {
                total + 16
            } else {
                total.saturating_sub(16)
            }
        }
        Alg::Block(_, Mode::Ecb | Mode::Cbc, true) => {
            if encrypt || total % bs != 0 {
                (total / bs + 1) * bs
            } else {
                total
            }
        }
        _ => total,
    } as i32)
}

fn cipher_aad(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    cipher_ready(ev, h)?;
    if arg(args, 1).is_null() {
        return ev.throw_java(IAE, Some("src buffer is null"));
    }
    let data = cipher_input(ev, desc, args)?;
    let gcm = with::<Cipher, _>(h, |c| match (&mut c.op, c.alg) {
        (Some(Op::Block(k)), Alg::Block(_, Mode::Gcm, _)) => {
            k.update_aad(&data);
            true
        }
        _ => false,
    })?;
    if gcm {
        void()
    } else {
        ev.throw_java("Ljava/lang/UnsupportedOperationException;", None)
    }
}

/// `update` and `doFinal` from one `ByteBuffer` into another.
fn cipher_buffers(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    _: &NativeHandle,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let (source, target) = (arg(args, 1), arg(args, 2));
    let room = ev.buffer_room(&target)?;
    let input = ev.buffer_drain(&source)?;
    let input = ev.new_bytes(&input)?;
    let out = ev.java_call(&EvalValue::Ref(id), name, "([B)[B", &[input])?;
    let out = match out {
        Some(out) if !out.is_null() => ev.bytes_of(&out)?,
        _ => Vec::new(),
    };
    if out.len() > room {
        let message = format!(
            "Need at least {} bytes of space in output buffer",
            out.len()
        );
        return ev.throw_java("Ljavax/crypto/ShortBufferException;", Some(&message));
    }
    ev.buffer_fill(&target, &out)?;
    ret_int(out.len() as i32)
}

fn cipher_wrap(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let mode = with::<Cipher, _>(h, |c| c.op_mode)?;
    if name == "wrap" {
        if mode != 3 {
            return ev.throw_java(ISE, Some("Cipher not initialized for wrapping keys"));
        }
        let key = key_bytes(ev, &arg(args, 1))?;
        let out = run_final(ev, h, &key)?;
        return ev.new_bytes(&out).map(Some);
    }
    if mode != 4 {
        return ev.throw_java(ISE, Some("Cipher not initialized for unwrapping keys"));
    }
    if int(args, 3)? != 3 {
        return refuse(
            Reason::Unmodelled,
            "Cipher.unwrap of a public or private key",
        );
    }
    let sealed = ev.bytes_of(&arg(args, 1))?;
    let alg = ev.read_str_req(&arg(args, 2), "Cipher.unwrap algorithm")?;
    let key = run_final(ev, h, &sealed)?;
    new_key(ev, key, &alg).map(Some)
}

impl Evaluator<'_, '_> {
    /// `cipher.update(b)`, `null` as no bytes.
    pub(crate) fn cipher_update(&mut self, cipher: &EvalValue, b: &[u8]) -> EvalResult<Vec<u8>> {
        if let Some(h) = self.native_of::<Cipher>(cipher) {
            return run_update(self, &h, b);
        }
        let arr = self.new_bytes(b)?;
        let out = self.java_call(cipher, "update", "([B)[B", &[arr])?;
        self.bytes_or_empty(out)
    }

    fn cipher_finish(&mut self, cipher: &EvalValue) -> EvalResult<Vec<u8>> {
        if let Some(h) = self.native_of::<Cipher>(cipher) {
            return run_final(self, &h, &[]);
        }
        let out = self.java_call(cipher, "doFinal", "()[B", &[])?;
        self.bytes_or_empty(out)
    }

    fn bytes_or_empty(&mut self, v: Option<EvalValue>) -> EvalResult<Vec<u8>> {
        match v {
            Some(v) if !v.is_null() => self.bytes_of(&v),
            _ => Ok(Vec::new()),
        }
    }

    /// `doFinal()` in `CipherInputStream`: a padding or length error becomes an `IOException`.
    pub(crate) fn cipher_finish_io(&mut self, cipher: &EvalValue) -> EvalResult<Vec<u8>> {
        let out = self.cipher_finish(cipher);
        let class = self.finish_error(&out);
        match class {
            Some(text) => {
                self.pending_exception = None;
                self.throw_java(IO_EXCEPTION, Some(&text))
            }
            None => out,
        }
    }

    /// `doFinal()` in `CipherOutputStream.close()`, which drops a padding or length error.
    pub(crate) fn cipher_finish_quietly(&mut self, cipher: &EvalValue) -> EvalResult<Vec<u8>> {
        let out = self.cipher_finish(cipher);
        if self.finish_error(&out).is_some() {
            self.pending_exception = None;
            return Ok(Vec::new());
        }
        out
    }

    /// `doFinal()` for its reset alone.
    pub(crate) fn cipher_reset_quietly(&mut self, cipher: &EvalValue) -> EvalResult<()> {
        self.cipher_finish_quietly(cipher).map(|_| ())
    }

    /// `toString()` of the `BadPaddingException` or `IllegalBlockSizeException` `out` threw.
    fn finish_error<T>(&self, out: &EvalResult<T>) -> Option<String> {
        let refusal = out.as_ref().err()?;
        if refusal.reason != Reason::Throws {
            return None;
        }
        let info = self.heap.exception_info(self.pending_exception?)?;
        [BAD_PADDING, BLOCK_SIZE]
            .iter()
            .any(|c| crate::jdk::is_jdk_exception_subtype(&info.class, c))
            .then(|| crate::jdk::stack::format_throwable(&info.class, info.message.as_deref()))
    }
}

class! {
    CIPHER = "Ljavax/crypto/Cipher;" extends "Ljava/lang/Object;" implements [];
    static "getInstance" "(Ljava/lang/String;)Ljavax/crypto/Cipher;" => cipher_get_instance;
    static "getInstance" "(Ljava/lang/String;Ljava/lang/String;)Ljavax/crypto/Cipher;" => cipher_get_instance;
    static "getInstance" "(Ljava/lang/String;Ljava/security/Provider;)Ljavax/crypto/Cipher;" => cipher_get_instance;
    static "getMaxAllowedKeyLength" "(Ljava/lang/String;)I" => |ev, _, _, _, _| {
        ev.charge(1)?;
        ret_int(i32::MAX)
    };
    fn "init" "(ILjava/security/Key;)V" => cipher_init;
    fn "init" "(ILjava/security/Key;Ljava/security/SecureRandom;)V" => cipher_init;
    fn "init" "(ILjava/security/Key;Ljava/security/spec/AlgorithmParameterSpec;)V" => cipher_init;
    fn "init" "(ILjava/security/Key;Ljava/security/spec/AlgorithmParameterSpec;Ljava/security/SecureRandom;)V" => cipher_init;
    fn "update" "([B)[B" => cipher_update_call;
    fn "update" "([BII)[B" => cipher_update_call;
    fn "update" "([BII[B)I" => cipher_update_call;
    fn "update" "([BII[BI)I" => cipher_update_call;
    fn "updateAAD" "([B)V" => cipher_aad;
    fn "updateAAD" "([BII)V" => cipher_aad;
    fn "doFinal" "()[B" => cipher_final_call;
    fn "doFinal" "([B)[B" => cipher_final_call;
    fn "doFinal" "([BI)I" => cipher_final_call;
    fn "doFinal" "([BII)[B" => cipher_final_call;
    fn "doFinal" "([BII[B)I" => cipher_final_call;
    fn "doFinal" "([BII[BI)I" => cipher_final_call;
    fn "update" | "doFinal" "(Ljava/nio/ByteBuffer;Ljava/nio/ByteBuffer;)I" => cipher_buffers;
    fn "wrap" "(Ljava/security/Key;)[B" => cipher_wrap;
    fn "unwrap" "([BLjava/lang/String;I)Ljava/security/Key;" => cipher_wrap;
    fn "getAlgorithm" "()Ljava/lang/String;" => cipher_query;
    fn "getIV" "()[B" => cipher_query;
    fn "getBlockSize" "()I" => cipher_query;
    fn "getOutputSize" "(I)I" => cipher_query;
}

// ---------------------------------------------------------------------------
// Mac
// ---------------------------------------------------------------------------

#[derive(Debug)]
pub struct Mac {
    name: String,
    alg: DigestAlg,
    key: Option<Vec<u8>>,
    data: Vec<u8>,
}

native_object!(Mac, _s => "Ljavax/crypto/Mac;");

fn digest_named(name: &str) -> Option<DigestAlg> {
    Some(match name {
        "MD5" => DigestAlg::Md5,
        "SHA" | "SHA1" => DigestAlg::Sha1,
        "SHA224" => DigestAlg::Sha224,
        "SHA256" => DigestAlg::Sha256,
        "SHA384" => DigestAlg::Sha384,
        "SHA512" => DigestAlg::Sha512,
        _ => return None,
    })
}

/// `name` upper-cased without the separators provider aliases use.
fn folded(name: &str) -> String {
    name.chars()
        .filter(|c| !matches!(c, '-' | '/' | '_'))
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

fn mac_get_instance(
    ev: &mut Evaluator<'_, '_>,
    class: &str,
    member: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let name = ev.read_str_req(&arg(args, 0), "Mac.getInstance(null)")?;
    let Some(alg) = folded(&name).strip_prefix("HMAC").and_then(digest_named) else {
        return ev.session_member(class, member, desc, args);
    };
    ev.alloc_native(make_native(Mac {
        name,
        alg,
        key: None,
        data: Vec::new(),
    }))
    .map(Some)
}

fn mac_init(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let key = key_bytes(ev, &arg(args, 1))?;
    if desc != "(Ljava/security/Key;)V" && !arg(args, 2).is_null() {
        return ev.throw_java(INVALID_PARAMS, Some("unknown parameter type"));
    }
    with::<Mac, _>(h, |m| {
        m.key = Some(key);
        m.data.clear();
    })?;
    void()
}

fn mac_ready(ev: &mut Evaluator<'_, '_>, h: &NativeHandle) -> EvalResult<()> {
    ev.charge(1)?;
    if with::<Mac, _>(h, |m| m.key.is_none())? {
        return ev.throw_java(ISE, Some("MAC not initialized"));
    }
    Ok(())
}

fn mac_update(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    mac_ready(ev, h)?;
    let data = match desc {
        "(B)V" => vec![int(args, 1)? as u8],
        "([B)V" if arg(args, 1).is_null() => Vec::new(),
        "([B)V" => ev.bytes_of(&arg(args, 1))?,
        _ => {
            let b = arg(args, 1);
            let n = if b.is_null() { 0 } else { ev.array_len(&b)? };
            if range(int(args, 2)?, int(args, 3)?, n).is_none() {
                return ev.throw_java(IAE, Some("Bad arguments"));
            }
            ev.bytes_at(&b, int(args, 2)?, int(args, 3)?)?
        }
    };
    with::<Mac, _>(h, |m| m.data.extend(data))?;
    void()
}

fn mac_final(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    mac_ready(ev, h)?;
    if desc == "([B)[B" && !arg(args, 1).is_null() {
        let more = ev.bytes_of(&arg(args, 1))?;
        with::<Mac, _>(h, |m| m.data.extend(more))?;
    }
    let n = with::<Mac, _>(h, |m| m.data.len())?;
    ev.charge(n as u64)?;
    let out = with::<Mac, _>(h, |m| {
        let data = std::mem::take(&mut m.data);
        hmac(m.alg, m.key.as_deref().unwrap_or(&[]), &data)
    })?;
    if desc == "([BI)V" {
        let (buf, off) = (arg(args, 1), int(args, 2)?);
        let total = ev.array_len(&buf)?;
        if range(off, out.len() as i32, total).is_none() {
            let msg = "Cannot store MAC in output buffer";
            return ev.throw_java(SHORT_BUFFER, Some(msg));
        }
        ev.store_bytes(&buf, off as usize, &out)?;
        return void();
    }
    ev.new_bytes(&out).map(Some)
}

class! {
    MAC = "Ljavax/crypto/Mac;" extends "Ljava/lang/Object;" implements ["Ljava/lang/Cloneable;"];
    static "getInstance" "(Ljava/lang/String;)Ljavax/crypto/Mac;" => mac_get_instance;
    static "getInstance" "(Ljava/lang/String;Ljava/lang/String;)Ljavax/crypto/Mac;" => mac_get_instance;
    static "getInstance" "(Ljava/lang/String;Ljava/security/Provider;)Ljavax/crypto/Mac;" => mac_get_instance;
    fn "init" "(Ljava/security/Key;)V" => mac_init;
    fn "init" "(Ljava/security/Key;Ljava/security/spec/AlgorithmParameterSpec;)V" => mac_init;
    fn "update" "(B)V" => mac_update;
    fn "update" "([B)V" => mac_update;
    fn "update" "([BII)V" => mac_update;
    fn "doFinal" "()[B" => mac_final;
    fn "doFinal" "([B)[B" => mac_final;
    fn "doFinal" "([BI)V" => mac_final;
    fn "reset" "()V" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        with::<Mac, _>(h, |m| m.data.clear())?;
        void()
    };
    fn "getMacLength" "()I" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        ret_int(with::<Mac, _>(h, |m| digest(m.alg, &[]).len())? as i32)
    };
    fn "getAlgorithm" "()Ljava/lang/String;" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        let name = with::<Mac, _>(h, |m| m.name.clone())?;
        ev.alloc_str(&name).map(Some)
    };
}

// ---------------------------------------------------------------------------
// SecretKeyFactory and KeyGenerator
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
enum KeyKind {
    /// PBKDF2 with this HMAC; whether the password is taken as 8-bit characters.
    Pbkdf2(DigestAlg, bool),
    Des,
    DesEde,
}

#[derive(Debug)]
pub struct KeyFactory {
    name: String,
    kind: KeyKind,
}

native_object!(KeyFactory, _s => "Ljavax/crypto/SecretKeyFactory;");

fn factory_get_instance(
    ev: &mut Evaluator<'_, '_>,
    class: &str,
    member: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let name = ev.read_str_req(&arg(args, 0), "SecretKeyFactory.getInstance(null)")?;
    let upper = folded(&name);
    let kind = match upper.as_str() {
        "DES" => Some(KeyKind::Des),
        "DESEDE" | "TRIPLEDES" => Some(KeyKind::DesEde),
        _ => upper.strip_prefix("PBKDF2WITHHMAC").and_then(|d| {
            let narrow = d.strip_suffix("AND8BIT");
            digest_named(narrow.unwrap_or(d).trim_end_matches("ANDUTF8"))
                .map(|alg| KeyKind::Pbkdf2(alg, narrow.is_some()))
        }),
    };
    match kind {
        Some(kind) => ev
            .alloc_native(make_native(KeyFactory { name, kind }))
            .map(Some),
        None => ev.session_member(class, member, desc, args),
    }
}

fn factory_generate(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let spec = arg(args, 1);
    let (name, kind) = with::<KeyFactory, _>(h, |f| (f.name.clone(), f.kind))?;
    let KeyKind::Pbkdf2(alg, narrow) = kind else {
        let key = if let Some(k) = ev.native_of::<BytesSpec>(&spec) {
            with::<BytesSpec, _>(&k, |k| k.bytes.clone())?
        } else if let Some(k) = ev.native_of::<KeySpec>(&spec) {
            with::<KeySpec, _>(&k, |k| k.key.clone())?
        } else {
            return ev.throw_java(INVALID_KEY_SPEC, Some("Invalid KeySpec"));
        };
        let alg = if matches!(kind, KeyKind::Des) {
            "DES"
        } else {
            "DESede"
        };
        return new_key(ev, key, alg).map(Some);
    };
    let Some(p) = ev.native_of::<PbeSpec>(&spec) else {
        return ev.throw_java(INVALID_KEY_SPEC, Some("Invalid KeySpec"));
    };
    let (password, salt, rounds, bits) = with::<PbeSpec, _>(&p, |p| {
        (p.password.clone(), p.salt.clone(), p.rounds, p.bits)
    })?;
    let Some(password) = password else {
        return ev.throw_java(ISE, Some("password has been cleared"));
    };
    let Some(salt) = salt else {
        return ev.throw_java(INVALID_KEY_SPEC, Some("missing required salt"));
    };
    if bits == 0 {
        return ev.throw_java(INVALID_KEY_SPEC, Some("missing key length"));
    }
    let password: Vec<u8> = if narrow {
        password.iter().map(|&c| c as u8).collect()
    } else {
        String::from_utf16_lossy(&password).into_bytes()
    };
    let len = bits as usize / 8;
    let blocks = len.div_ceil(digest(alg, &[]).len()) as u64;
    ev.charge(blocks.saturating_mul(rounds as u64).saturating_mul(4))?;
    let key = pbkdf2(alg, &password, &salt, rounds as u32, len);
    new_key(ev, key, &name).map(Some)
}

class! {
    SECRET_KEY_FACTORY = "Ljavax/crypto/SecretKeyFactory;" extends "Ljava/lang/Object;" implements [];
    static "getInstance" "(Ljava/lang/String;)Ljavax/crypto/SecretKeyFactory;" => factory_get_instance;
    static "getInstance" "(Ljava/lang/String;Ljava/lang/String;)Ljavax/crypto/SecretKeyFactory;" => factory_get_instance;
    fn "generateSecret" "(Ljava/security/spec/KeySpec;)Ljavax/crypto/SecretKey;" => factory_generate;
    fn "getAlgorithm" "()Ljava/lang/String;" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        let name = with::<KeyFactory, _>(h, |f| f.name.clone())?;
        ev.alloc_str(&name).map(Some)
    };
}

#[derive(Debug)]
pub struct KeyGenerator {
    name: String,
    len: usize,
    random: EvalValue,
}

native_object!(KeyGenerator, _s => "Ljavax/crypto/KeyGenerator;");

fn generator_get_instance(
    ev: &mut Evaluator<'_, '_>,
    class: &str,
    member: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let name = ev.read_str_req(&arg(args, 0), "KeyGenerator.getInstance(null)")?;
    let upper = folded(&name);
    let len = match upper.as_str() {
        "AES" => 32,
        "DES" => 8,
        "DESEDE" => 24,
        "RC4" | "ARC4" => 16,
        _ => match upper.strip_prefix("HMAC").and_then(digest_named) {
            Some(alg) => digest(alg, &[]).len(),
            None => return ev.session_member(class, member, desc, args),
        },
    };
    ev.alloc_native(make_native(KeyGenerator {
        name,
        len,
        random: EvalValue::Null,
    }))
    .map(Some)
}

fn generator_init(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    _: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let sized = desc.starts_with("(I");
    let random = if desc.contains("SecureRandom;") {
        arg(args, if sized { 2 } else { 1 })
    } else {
        EvalValue::Null
    };
    if sized {
        let bits = int(args, 1)?;
        let aes = with::<KeyGenerator, _>(h, |g| g.name.eq_ignore_ascii_case("AES"))?;
        if bits <= 0 || bits > 1 << 16 || (aes && !matches!(bits, 128 | 192 | 256)) {
            let msg = "Key size must be either 128, 192, or 256 bits";
            let class = "Ljava/security/InvalidParameterException;";
            return ev.throw_java(class, aes.then_some(msg));
        }
        let len = bits as usize;
        with::<KeyGenerator, _>(h, |g| {
            // DES key sizes leave out the parity bits.
            g.len = match (folded(&g.name).as_str(), len) {
                ("DES", _) => 8,
                ("DESEDE", 112) => 16,
                ("DESEDE", _) => 24,
                _ => len.div_ceil(8),
            };
        })?;
    }
    with::<KeyGenerator, _>(h, |g| g.random = random)?;
    void()
}

class! {
    KEY_GENERATOR = "Ljavax/crypto/KeyGenerator;" extends "Ljava/lang/Object;" implements [];
    static "getInstance" "(Ljava/lang/String;)Ljavax/crypto/KeyGenerator;" => generator_get_instance;
    static "getInstance" "(Ljava/lang/String;Ljava/lang/String;)Ljavax/crypto/KeyGenerator;" => generator_get_instance;
    fn "init" "(I)V" => generator_init;
    fn "init" "(ILjava/security/SecureRandom;)V" => generator_init;
    fn "init" "(Ljava/security/SecureRandom;)V" => generator_init;
    fn "generateKey" "()Ljavax/crypto/SecretKey;" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        let (name, len, random) =
            with::<KeyGenerator, _>(h, |g| (g.name.clone(), g.len, g.random.clone()))?;
        let mut key = random_bytes(ev, &random, len)?;
        if folded(&name).starts_with("DES") {
            // Odd parity, as the DES generators set it.
            for b in &mut key {
                *b = (*b & 0xfe) | u8::from((*b >> 1).count_ones() % 2 == 0);
            }
        }
        new_key(ev, key, &name).map(Some)
    };
    fn "getAlgorithm" "()Ljava/lang/String;" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        let name = with::<KeyGenerator, _>(h, |g| g.name.clone())?;
        ev.alloc_str(&name).map(Some)
    };
}

pub static ALL_CLASSES: &[&ClassDef] = &[
    &SECRET_KEY_SPEC,
    &IV_PARAMETER_SPEC,
    &GCM_PARAMETER_SPEC,
    &DES_KEY_SPEC,
    &DESEDE_KEY_SPEC,
    &PBE_KEY_SPEC,
    &CIPHER,
    &MAC,
    &SECRET_KEY_FACTORY,
    &KEY_GENERATOR,
];

//! `android.net.Uri` and `Uri.Builder`, after AOSP's `Uri.java` and `UriCodec.java`.
//!
//! A `Uri` is its text, as `Uri.parse` keeps it, and its members read the text each time.

use super::ClassDef;
use super::NativeHandle;
use super::builtins::make_native;
use super::collections::Kind;
use super::support::{Handled, NPE, arg, ret_bool, ret_int, with};
use crate::android_sandbox::AndroidObj;
use crate::eval::Evaluator;
use crate::refusal::{EvalResult, Reason, refuse};
use crate::value::{EvalValue, ObjId};

const URI: &str = "Landroid/net/Uri;";
const UNSUPPORTED: &str = "Ljava/lang/UnsupportedOperationException;";

/// The parts of a URI, encoded. `None` is Java's `null`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Parts {
    scheme: Option<String>,
    /// The scheme-specific part of an opaque URI.
    opaque: Option<String>,
    authority: Option<String>,
    path: Option<String>,
    query: Option<String>,
    fragment: Option<String>,
}

impl Parts {
    /// `StringUri`: everything before the first `:` is the scheme, whatever it holds.
    fn parse(text: &str) -> Self {
        let (scheme, rest) = match text.split_once(':') {
            Some((s, r)) => (Some(s), r),
            None => (None, text),
        };
        let (ssp, fragment) = split(rest, '#');
        let (body, query) = split(ssp, '?');
        let mut parts = Self {
            scheme: scheme.map(str::to_owned),
            query: query.map(str::to_owned),
            fragment: fragment.map(str::to_owned),
            ..Self::default()
        };
        if scheme.is_some() && !rest.starts_with('/') {
            parts.opaque = Some(ssp.to_owned());
        } else if let Some(after) = body.strip_prefix("//") {
            // A `\` ends the authority as a `/` does.
            let (authority, path) = after.split_at(after.find(['/', '\\']).unwrap_or(after.len()));
            parts.authority = Some(authority.to_owned());
            parts.path = Some(path.to_owned());
        } else {
            parts.path = Some(body.to_owned());
        }
        parts
    }

    /// Everything between the scheme and the fragment.
    fn ssp(&self) -> String {
        if let Some(ssp) = &self.opaque {
            return ssp.clone();
        }
        let mut out = String::new();
        if let Some(authority) = &self.authority {
            out.push_str("//");
            out.push_str(authority);
        }
        out.push_str(self.path.as_deref().unwrap_or(""));
        if let Some(query) = self.query.as_deref().filter(|q| !q.is_empty()) {
            out.push('?');
            out.push_str(query);
        }
        out
    }

    fn text(&self) -> String {
        let mut out = String::new();
        if let Some(scheme) = &self.scheme {
            out.push_str(scheme);
            out.push(':');
        }
        out.push_str(&self.ssp());
        if let Some(fragment) = self.fragment.as_deref().filter(|f| !f.is_empty()) {
            out.push('#');
            out.push_str(fragment);
        }
        out
    }

    /// The user information, the host and the port of the authority.
    fn server(&self) -> Option<(Option<&str>, &str, i32)> {
        let authority = self.authority.as_deref()?;
        let (user, host) = match authority.rsplit_once('@') {
            Some((user, host)) => (Some(user), host),
            None => (None, authority),
        };
        // Only a `:` with nothing but digits after it starts a port.
        match host.rsplit_once(':') {
            Some((host, port)) if port.bytes().all(|b| b.is_ascii_digit()) => {
                Some((user, host, port.parse().unwrap_or(-1)))
            }
            _ => Some((user, host, -1)),
        }
    }

    fn segments(&self) -> impl DoubleEndedIterator<Item = String> + '_ {
        let path = self.path.as_deref().unwrap_or("");
        path.split('/').filter(|s| !s.is_empty()).map(plain)
    }

    /// `PathPart.appendEncodedSegment`: a new path is absolute.
    fn append_segment(&mut self, segment: &str) {
        let path = self.path.get_or_insert_with(String::new);
        if !path.ends_with('/') {
            path.push('/');
        }
        path.push_str(segment);
    }
}

fn split(text: &str, at: char) -> (&str, Option<&str>) {
    match text.split_once(at) {
        Some((before, after)) => (before, Some(after)),
        None => (text, None),
    }
}

/// `Uri.encode(s, allow)`.
fn encode(text: &str, allow: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_ascii_alphanumeric() || "_-!.~'()*".contains(c) || allow.contains(c) {
            out.push(c);
            continue;
        }
        for &b in c.encode_utf8(&mut [0; 4]).as_bytes() {
            out.push('%');
            for digit in [b >> 4, b & 0xf] {
                out.push(
                    char::from_digit(u32::from(digit), 16)
                        .unwrap_or('0')
                        .to_ascii_uppercase(),
                );
            }
        }
    }
    out
}

/// `UriCodec.decode` in UTF-8, which marks what it cannot decode with U+FFFD.
fn decode(text: &str, convert_plus: bool) -> String {
    fn flush(out: &mut String, bytes: &mut Vec<u8>) {
        out.push_str(&String::from_utf8_lossy(bytes));
        bytes.clear();
    }
    let mut out = String::with_capacity(text.len());
    let mut bytes = Vec::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            flush(&mut out, &mut bytes);
            out.push(if convert_plus && c == '+' { ' ' } else { c });
            continue;
        }
        let mut value = 0u8;
        for _ in 0..2 {
            let Some(c) = chars.next() else {
                flush(&mut out, &mut bytes);
                out.push(char::REPLACEMENT_CHARACTER);
                return out;
            };
            let Some(digit) = c.to_digit(16) else {
                // Android still adds the digits it has as a byte.
                flush(&mut out, &mut bytes);
                out.push(char::REPLACEMENT_CHARACTER);
                break;
            };
            value = (value << 4) | digit as u8;
        }
        bytes.push(value);
    }
    flush(&mut out, &mut bytes);
    out
}

fn plain(text: &str) -> String {
    decode(text, false)
}

impl Evaluator<'_, '_> {
    fn new_uri(&mut self, parts: &Parts) -> Handled {
        let text = parts.text();
        self.charge(1 + text.len() as u64 / 8)?;
        // Android keeps the parts of a built `Uri`. A few combinations, an empty query or a
        // path that starts with `//` for example, read back differently from the text.
        if Parts::parse(&text) != *parts {
            return refuse(Reason::Unmodelled, "Uri with parts its text does not show");
        }
        self.alloc_android_obj(URI, AndroidObj::Uri(text)).map(Some)
    }

    fn new_uri_builder(&mut self, mut parts: Parts) -> Handled {
        if parts.opaque.is_some() {
            // It is in the scheme-specific part.
            parts.query = None;
        }
        self.alloc_native(make_native(Builder(parts))).map(Some)
    }

    fn uri_parts(&mut self, v: &EvalValue) -> EvalResult<Parts> {
        self.object_id(v)?;
        match self.android_obj(v) {
            Some(AndroidObj::Uri(text)) => Ok(Parts::parse(text)),
            _ => refuse(Reason::Unmodelled, "Uri of another class"),
        }
    }

    /// The members of a `Uri`, without those of `Object`.
    pub(crate) fn try_uri_call(
        &mut self,
        text: &str,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<Handled> {
        if let Err(r) = self.charge(1 + text.len() as u64 / 8) {
            return Some(Err(r));
        }
        let uri = Parts::parse(text);
        let decoded = |s: Option<&str>| s.map(plain);
        let out = match (name, desc) {
            (_, "()Ljava/lang/String;") => {
                let user = uri.server().and_then(|(user, ..)| user);
                let text = match name {
                    "getScheme" => uri.scheme,
                    "getEncodedSchemeSpecificPart" => Some(uri.ssp_of(text)),
                    "getSchemeSpecificPart" => Some(plain(&uri.ssp_of(text))),
                    "getEncodedAuthority" => uri.authority,
                    "getAuthority" => decoded(uri.authority.as_deref()),
                    "getEncodedUserInfo" => user.map(str::to_owned),
                    "getUserInfo" => decoded(user),
                    "getHost" => uri.server().map(|(_, host, _)| plain(host)),
                    "getEncodedPath" => uri.path,
                    "getPath" => decoded(uri.path.as_deref()),
                    "getLastPathSegment" => uri.segments().next_back(),
                    "getEncodedQuery" => uri.query,
                    "getQuery" => decoded(uri.query.as_deref()),
                    "getEncodedFragment" => uri.fragment,
                    "getFragment" => decoded(uri.fragment.as_deref()),
                    _ => return None,
                };
                self.opt_str_result(text.as_deref())
            }
            ("getPort", "()I") => ret_int(uri.server().map_or(-1, |(.., port)| port)),
            ("isHierarchical", "()Z") => ret_bool(uri.opaque.is_none()),
            ("isOpaque", "()Z") => ret_bool(uri.opaque.is_some()),
            ("isRelative", "()Z") => ret_bool(uri.scheme.is_none()),
            ("isAbsolute", "()Z") => ret_bool(uri.scheme.is_some()),
            ("getPathSegments", "()Ljava/util/List;") => self.path_segments(&uri),
            ("getQueryParameter", "(Ljava/lang/String;)Ljava/lang/String;") => {
                self.query_parameter(&uri, &arg(args, 1))
            }
            ("buildUpon", "()Landroid/net/Uri$Builder;") => self.new_uri_builder(uri),
            _ => return None,
        };
        Some(out)
    }

    fn path_segments(&mut self, uri: &Parts) -> Handled {
        let mut items = Vec::new();
        for segment in uri.segments() {
            items.push(self.alloc_str(&segment)?);
        }
        let class = "Ljava/util/Collections$UnmodifiableRandomAccessList;";
        self.new_coll(class, Kind::Frozen(items)).map(Some)
    }

    fn query_parameter(&mut self, uri: &Parts, key: &EvalValue) -> Handled {
        if uri.opaque.is_some() {
            return self.throw_java(UNSUPPORTED, Some("This isn't a hierarchical URI."));
        }
        let Some(key) = self.read_str_opt(key)? else {
            return self.throw_java(NPE, Some("key"));
        };
        let key = encode(&key, "");
        let value = uri.query.as_deref().and_then(|query| {
            query.split('&').find_map(|pair| {
                let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
                (name == key).then(|| decode(value, true))
            })
        });
        self.opt_str_result(value.as_deref())
    }
}

impl Parts {
    /// The scheme-specific part as `text`, which these parts come from, has it.
    fn ssp_of(&self, text: &str) -> String {
        let rest = match &self.scheme {
            Some(scheme) => text.get(scheme.len() + 1..).unwrap_or(""),
            None => text,
        };
        split(rest, '#').0.to_owned()
    }
}

class! {
    URI_CLASS = "Landroid/net/Uri;" extends "Ljava/lang/Object;"
        implements ["Landroid/os/Parcelable;", "Ljava/lang/Comparable;"];
    static "parse" "(Ljava/lang/String;)Landroid/net/Uri;" => |ev, _, _, _, args| {
        ev.charge(1)?;
        let Some(text) = ev.read_str_opt(&arg(args, 0))? else {
            return ev.throw_java(NPE, Some("uriString"));
        };
        ev.alloc_android_obj(URI, AndroidObj::Uri(text)).map(Some)
    };
    static "encode" "(Ljava/lang/String;)Ljava/lang/String;" => codec;
    static "encode" "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;" => codec;
    static "decode" "(Ljava/lang/String;)Ljava/lang/String;" => codec;
    static "fromParts" "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Landroid/net/Uri;" => |ev, _, _, _, args| {
        let Some(scheme) = ev.read_str_opt(&arg(args, 0))? else {
            return ev.throw_java(NPE, Some("scheme"));
        };
        let Some(ssp) = ev.read_str_opt(&arg(args, 1))? else {
            return ev.throw_java(NPE, Some("ssp"));
        };
        let fragment = ev.read_str_opt(&arg(args, 2))?;
        ev.new_uri(&Parts {
            scheme: Some(scheme),
            opaque: Some(encode(&ssp, "")),
            fragment: fragment.map(|f| encode(&f, "")),
            ..Parts::default()
        })
    };
    static "withAppendedPath" "(Landroid/net/Uri;Ljava/lang/String;)Landroid/net/Uri;" => |ev, _, _, _, args| {
        let mut parts = ev.uri_parts(&arg(args, 0))?;
        let segment = ev.read_str_opt(&arg(args, 1))?;
        if parts.opaque.take().is_some() {
            parts.query = None;
        }
        parts.append_segment(segment.as_deref().unwrap_or("null"));
        build(ev, parts)
    };
}

/// `Uri.encode` and `Uri.decode`.
fn codec(ev: &mut Evaluator<'_, '_>, _: &str, name: &str, _: &str, args: &[EvalValue]) -> Handled {
    ev.charge(1)?;
    let Some(text) = ev.read_str_opt(&arg(args, 0))? else {
        return Ok(Some(EvalValue::Null));
    };
    let out = if name == "encode" {
        let allow = ev.read_str_opt(&arg(args, 1))?;
        encode(&text, allow.as_deref().unwrap_or(""))
    } else {
        plain(&text)
    };
    ev.alloc_str(&out).map(Some)
}

/// `Uri.Builder`, whose parts are encoded as they come.
#[derive(Debug)]
struct Builder(Parts);

native_object!(Builder, _s => "Landroid/net/Uri$Builder;");

/// `Builder.build()`.
fn build(ev: &mut Evaluator<'_, '_>, mut parts: Parts) -> Handled {
    finish(ev, &mut parts)?;
    ev.new_uri(&parts)
}

/// The checks and changes of `Builder.build()`.
fn finish(ev: &mut Evaluator<'_, '_>, parts: &mut Parts) -> EvalResult<()> {
    if parts.opaque.is_some() {
        if parts.scheme.is_none() {
            return ev.throw_java(UNSUPPORTED, Some("An opaque URI must have a scheme."));
        }
        parts.authority = None;
        parts.path = None;
        parts.query = None;
        return Ok(());
    }
    let path = parts.path.get_or_insert_with(String::new);
    let absolute = parts.scheme.is_some() || parts.authority.is_some();
    if absolute && !path.is_empty() && !path.starts_with('/') {
        path.insert(0, '/');
    }
    Ok(())
}

/// The members of `Uri.Builder` that change a part.
fn change(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    // Appending copies the path or the query.
    let len = with::<Builder, _>(h, |Builder(b)| {
        let parts = b.path.iter().chain(&b.query);
        parts.map(|s| s.len() as u64).sum::<u64>()
    })?;
    ev.charge(1 + len / 8)?;
    let text = ev.read_str_opt(&arg(args, 1))?;
    let value = ev.read_str_opt(&arg(args, 2))?;
    if name == "scheme" && text.as_deref().is_some_and(|s| s.contains("://")) {
        // New Android versions remove it, older ones keep it.
        return refuse(Reason::Unmodelled, "Uri.Builder.scheme with ://");
    }
    if matches!(name, "opaquePart" | "encodedOpaquePart") && text.is_none() {
        // The text has "null" where the part is null.
        return refuse(Reason::Unmodelled, "Uri.Builder.opaquePart(null)");
    }
    let encoded = |allow| text.as_deref().map(|t| encode(t, allow));
    with::<Builder, _>(h, |Builder(b)| {
        if !matches!(name, "scheme" | "fragment" | "encodedFragment") {
            // The other parts make the URI hierarchical.
            b.opaque = None;
        }
        match name {
            "scheme" => b.scheme.clone_from(&text),
            "opaquePart" => b.opaque = encoded(""),
            "encodedOpaquePart" => b.opaque.clone_from(&text),
            "authority" => b.authority = encoded(""),
            "encodedAuthority" => b.authority.clone_from(&text),
            "path" => b.path = encoded("/"),
            "encodedPath" => b.path.clone_from(&text),
            // Java joins the strings, so `null` is the text "null".
            "appendPath" => b.append_segment(encoded("").as_deref().unwrap_or("null")),
            "appendEncodedPath" => b.append_segment(text.as_deref().unwrap_or("null")),
            "query" => b.query = encoded(""),
            "encodedQuery" => b.query.clone_from(&text),
            "clearQuery" => b.query = None,
            "appendQueryParameter" => {
                let query = b.query.get_or_insert_with(String::new);
                if !query.is_empty() {
                    query.push('&');
                }
                query.push_str(encoded("").as_deref().unwrap_or("null"));
                query.push('=');
                let value = value.as_deref().map(|v| encode(v, ""));
                query.push_str(value.as_deref().unwrap_or("null"));
            }
            "fragment" => b.fragment = encoded(""),
            _ => b.fragment.clone_from(&text),
        }
    })?;
    Ok(Some(EvalValue::Ref(id)))
}

class! {
    URI_BUILDER = "Landroid/net/Uri$Builder;" extends "Ljava/lang/Object;" implements [];
    new "()V" => |ev, recv, _, _| {
        ev.charge(1)?;
        ev.init_native_obj(recv, make_native(Builder(Parts::default())))
    };
    fn "scheme" | "opaquePart" | "encodedOpaquePart" | "authority" | "encodedAuthority" | "path"
        | "encodedPath" | "appendPath" | "appendEncodedPath" | "query" | "encodedQuery" | "fragment"
        | "encodedFragment" "(Ljava/lang/String;)Landroid/net/Uri$Builder;" => change;
    fn "appendQueryParameter" "(Ljava/lang/String;Ljava/lang/String;)Landroid/net/Uri$Builder;" => change;
    fn "clearQuery" "()Landroid/net/Uri$Builder;" => change;
    fn "build" "()Landroid/net/Uri;" => |ev, _, h, _, _, _| {
        let parts = with::<Builder, _>(h, |b| b.0.clone())?;
        build(ev, parts)
    };
    fn "toString" "()Ljava/lang/String;" => |ev, _, h, _, _, _| {
        let mut parts = with::<Builder, _>(h, |b| b.0.clone())?;
        finish(ev, &mut parts)?;
        ev.alloc_str(&parts.text()).map(Some)
    };
}

pub static ALL_CLASSES: &[&ClassDef] = &[&URI_CLASS, &URI_BUILDER];

//! The factories HTTP clients collect when they are made: `SocketFactory`, `SSLSocketFactory`,
//! `SSLContext`, `TrustManagerFactory` and `ProxySelector`, as objects with the class, identity
//! and life cycle they have on a device. There is no TLS and no network here: whatever opens a
//! socket, checks a certificate, lists cipher suites or selects a proxy is refused.

use super::builtins::make_native;
use super::support::{Handled, ISE, arg, void, with};
use super::{ClassDef, NativeHandle, NativeObject};
use crate::android_sandbox::sandbox_identity_string;
use crate::eval::Evaluator;
use crate::refusal::{Reason, refuse};
use crate::value::{ArrData, EvalValue, ObjId};

/// `SocketFactory.getDefault()`.
#[derive(Debug)]
pub struct PlainFactory;

native_object!(PlainFactory, _s => "Ljavax/net/DefaultSocketFactory;");

/// A factory of Conscrypt, Android's TLS provider.
#[derive(Debug)]
pub struct TlsFactory;

native_object!(TlsFactory, _s => "Lcom/android/org/conscrypt/OpenSSLSocketFactoryImpl;");

/// An `SSLContext`. What `init` gets is not kept, as nothing here would ask it.
#[derive(Debug)]
pub struct Context {
    ready: bool,
    /// The default one is ready from the start and refuses `init`.
    default: bool,
}

native_object!(Context, _s => "Ljavax/net/ssl/SSLContext;");

/// A `TrustManagerFactory`, and whether `init` ran.
#[derive(Debug)]
pub struct TrustFactory {
    ready: bool,
}

native_object!(TrustFactory, _s => "Ljavax/net/ssl/TrustManagerFactory;");

/// The trust manager of the app's network security configuration (Android 7 and later).
#[derive(Debug)]
pub struct RootTrustManager;

native_object!(RootTrustManager, _s => "Landroid/security/net/config/RootTrustManager;");

/// An `X509TrustManagerExtensions` of the [`RootTrustManager`].
#[derive(Debug)]
pub struct TrustExtensions;

native_object!(TrustExtensions, _s => "Landroid/net/http/X509TrustManagerExtensions;");

/// `ProxySelector.getDefault()`.
#[derive(Debug)]
pub struct DefaultProxySelector;

native_object!(DefaultProxySelector, _s => "Lsun/net/spi/DefaultProxySelector;");

/// The one object of the session under `key`.
fn default_object(ev: &mut Evaluator<'_, '_>, key: &str, object: impl NativeObject) -> Handled {
    ev.charge(1)?;
    ev.singleton(key, |ev| ev.alloc_native(make_native(object)))
        .map(Some)
}

/// `Object.toString()`. A program cannot know the implementation classes, so it is not found
/// there by the way of every other object.
fn identity_text(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    h: &NativeHandle,
    _: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let class = h.borrow().class_desc();
    ev.alloc_str(&sandbox_identity_string(class, id)).map(Some)
}

class! {
    SOCKET_FACTORY = "Ljavax/net/SocketFactory;" extends "Ljava/lang/Object;" implements [];
    static "getDefault" "()Ljavax/net/SocketFactory;" => |ev, _, _, _, _| {
        default_object(ev, "javax.net:default", PlainFactory)
    };
    fn "toString" "()Ljava/lang/String;" => identity_text;
}

class! {
    DEFAULT_SOCKET_FACTORY = "Ljavax/net/DefaultSocketFactory;" extends "Ljavax/net/SocketFactory;"
        implements [];
}

class! {
    SSL_SOCKET_FACTORY = "Ljavax/net/ssl/SSLSocketFactory;" extends "Ljavax/net/SocketFactory;"
        implements [];
    // `security.properties` names the class, and `getDefault` constructs it itself: it is not a
    // factory of the default `SSLContext`.
    static "getDefault" "()Ljavax/net/SocketFactory;" => |ev, _, _, _, _| {
        default_object(ev, "javax.net.ssl:default", TlsFactory)
    };
}

class! {
    CONSCRYPT_SOCKET_FACTORY = "Lcom/android/org/conscrypt/OpenSSLSocketFactoryImpl;"
        extends "Ljavax/net/ssl/SSLSocketFactory;" implements [];
}

class! {
    SSL_CONTEXT = "Ljavax/net/ssl/SSLContext;" extends "Ljava/lang/Object;" implements [];
    static "getDefault" "()Ljavax/net/ssl/SSLContext;" => |ev, _, _, _, _| {
        default_object(ev, "javax.net.ssl:context", Context { ready: true, default: true })
    };
    static "getInstance" "(Ljava/lang/String;)Ljavax/net/ssl/SSLContext;" => |ev, _, _, _, args| {
        ev.charge(1)?;
        ev.object_id(&arg(args, 0))?;
        let protocol = ev.read_str_req(&arg(args, 0), "SSLContext.getInstance")?;
        let default = protocol.eq_ignore_ascii_case("Default");
        let known = ["SSL", "TLS", "TLSv1", "TLSv1.1", "TLSv1.2"]
            .iter()
            .any(|name| protocol.eq_ignore_ascii_case(name))
            || (protocol.eq_ignore_ascii_case("TLSv1.3") && ev.app_install_sdk_int() >= 29);
        if !default && !known {
            return refuse(Reason::Unmodelled, "SSLContext of this protocol");
        }
        ev.alloc_native(make_native(Context { ready: default, default })).map(Some)
    };
    fn "init"
        "([Ljavax/net/ssl/KeyManager;[Ljavax/net/ssl/TrustManager;Ljava/security/SecureRandom;)V"
        => |ev, _, h, _, _, _| {
            ev.charge(1)?;
            let default = with::<Context, _>(h, |c| {
                c.ready = true;
                c.default
            })?;
            if default {
                let message = "Do not init() the default SSLContext ";
                return ev.throw_java("Ljava/security/KeyManagementException;", Some(message));
            }
            void()
        };
    // `OpenSSLContextImpl.engineGetSocketFactory` makes a new one for each call.
    fn "getSocketFactory" "()Ljavax/net/ssl/SSLSocketFactory;" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        if !with::<Context, _>(h, |c| c.ready)? {
            return ev.throw_java(ISE, Some("SSLContext is not initialized."));
        }
        ev.alloc_native(make_native(TlsFactory)).map(Some)
    };
}

class! {
    TRUST_MANAGER_FACTORY = "Ljavax/net/ssl/TrustManagerFactory;" extends "Ljava/lang/Object;"
        implements [];
    static "getDefaultAlgorithm" "()Ljava/lang/String;" => |ev, _, _, _, _| {
        ev.charge(1)?;
        ev.alloc_str("PKIX").map(Some)
    };
    static "getInstance" "(Ljava/lang/String;)Ljavax/net/ssl/TrustManagerFactory;"
        => |ev, _, _, _, args| {
            ev.charge(1)?;
            ev.object_id(&arg(args, 0))?;
            let algorithm = ev.read_str_req(&arg(args, 0), "TrustManagerFactory.getInstance")?;
            if !["PKIX", "X509"].iter().any(|name| algorithm.eq_ignore_ascii_case(name)) {
                return refuse(Reason::Unmodelled, "TrustManagerFactory of this algorithm");
            }
            ev.alloc_native(make_native(TrustFactory { ready: false })).map(Some)
        };
    // `null` stands for the certificates the app trusts by its configuration.
    fn "init" "(Ljava/security/KeyStore;)V" => |ev, _, h, _, _, args| {
        ev.charge(1)?;
        if !arg(args, 1).is_null() {
            return refuse(Reason::Unmodelled, "TrustManagerFactory with a KeyStore");
        }
        with::<TrustFactory, _>(h, |f| f.ready = true)?;
        void()
    };
    fn "getTrustManagers" "()[Ljavax/net/ssl/TrustManager;" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        if !with::<TrustFactory, _>(h, |f| f.ready)? {
            return ev.throw_java(ISE, Some("TrustManagerFactory not initialized"));
        }
        let manager = default_object(ev, "javax.net.ssl:trust", RootTrustManager)?;
        let items = ArrData::L(manager.into_iter().collect());
        ev.heap.array("[Ljavax/net/ssl/TrustManager;", items).map(Some)
    };
}

class! {
    ROOT_TRUST_MANAGER = "Landroid/security/net/config/RootTrustManager;"
        extends "Ljavax/net/ssl/X509ExtendedTrustManager;" implements [];
    fn "toString" "()Ljava/lang/String;" => identity_text;
}

class! {
    TRUST_EXTENSIONS = "Landroid/net/http/X509TrustManagerExtensions;" extends "Ljava/lang/Object;"
        implements [];
    // It looks for the check with a host name in the manager's class.
    new "(Ljavax/net/ssl/X509TrustManager;)V" => |ev, recv, _, args| {
        ev.charge(1)?;
        let manager = arg(args, 1);
        ev.object_id(&manager)?;
        if ev.native_of::<RootTrustManager>(&manager).is_none() {
            return refuse(Reason::Unmodelled, "X509TrustManagerExtensions of an app's manager");
        }
        ev.init_native_obj(recv, make_native(TrustExtensions))
    };
}

class! {
    PROXY_SELECTOR = "Ljava/net/ProxySelector;" extends "Ljava/lang/Object;" implements [];
    static "getDefault" "()Ljava/net/ProxySelector;" => |ev, _, _, _, _| {
        default_object(ev, "java.net:proxies", DefaultProxySelector)
    };
    fn "toString" "()Ljava/lang/String;" => identity_text;
}

class! {
    DEFAULT_PROXY_SELECTOR = "Lsun/net/spi/DefaultProxySelector;" extends "Ljava/net/ProxySelector;"
        implements [];
}

pub static ALL_CLASSES: &[&ClassDef] = &[
    &SOCKET_FACTORY,
    &DEFAULT_SOCKET_FACTORY,
    &SSL_SOCKET_FACTORY,
    &CONSCRYPT_SOCKET_FACTORY,
    &SSL_CONTEXT,
    &TRUST_MANAGER_FACTORY,
    &ROOT_TRUST_MANAGER,
    &TRUST_EXTENSIONS,
    &PROXY_SELECTOR,
    &DEFAULT_PROXY_SELECTOR,
];

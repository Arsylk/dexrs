//! `android.accounts`: `Account` and an `AccountManager` whose store starts empty.
//!
//! The app may manage accounts of every type, as if it had the authenticator for each. No
//! authenticator runs, so a token is only there after `setAuthToken`.

use std::collections::BTreeMap;

use super::builtins::make_native;
use super::support::{Handled, IAE, arg, ret_bool, void, with};
use super::{ClassDef, NativeHandle};
use crate::android_sandbox::AndroidObj;
use crate::eval::Evaluator;
use crate::refusal::{EvalResult, Reason, refuse};
use crate::value::{ArrData, BoxKind, EvalValue, Obj, ObjId};

/// An `Account`, which is its name and type.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Account {
    name: String,
    kind: String,
}

native_object!(Account, _s => "Landroid/accounts/Account;",
    fn to_java_string(&self) -> Option<String> {
        Some(format!("Account {{name={}, type={}}}", self.name, self.kind))
    }
    fn java_equals(&self, other: &dyn super::NativeObject) -> Option<bool> {
        Some(other.as_any().downcast_ref::<Self>() == Some(self))
    }
    fn java_hash_code(&self) -> Option<i32> {
        let hash = |s: &str| {
            s.encode_utf16()
                .fold(0i32, |h, u| h.wrapping_mul(31).wrapping_add(i32::from(u)))
        };
        let h = (17i32 * 31).wrapping_add(hash(&self.name));
        Some(h.wrapping_mul(31).wrapping_add(hash(&self.kind)))
    }
);

/// What the system keeps for an account.
#[derive(Debug)]
struct Stored {
    account: Account,
    password: Option<String>,
    user_data: BTreeMap<String, String>,
    /// By token type.
    tokens: BTreeMap<String, String>,
}

/// The `AccountManager` with the accounts of the phone, the oldest first.
#[derive(Debug, Default)]
struct Manager(Vec<Stored>);

native_object!(Manager, _s => "Landroid/accounts/AccountManager;");

impl Manager {
    fn find(&mut self, account: &Account) -> Option<&mut Stored> {
        self.0.iter_mut().find(|s| s.account == *account)
    }

    fn remove(&mut self, account: &Account) -> bool {
        let before = self.0.len();
        self.0.retain(|s| s.account != *account);
        self.0.len() < before
    }
}

/// An `AccountManagerFuture` that is done.
#[derive(Debug)]
struct Done(EvalValue);

native_object!(Done, _s => "Landroid/accounts/AccountManager$AmsTask;");

/// Puts `value` at `key`, or takes the key away for Java's `null`, which reads the same.
fn put(map: &mut BTreeMap<String, String>, key: String, value: Option<String>) {
    match value {
        Some(v) => map.insert(key, v),
        None => map.remove(&key),
    };
}

impl Evaluator<'_, '_> {
    /// `getSystemService("account")`.
    pub(crate) fn account_manager(&mut self) -> EvalResult<EvalValue> {
        self.singleton("account:manager", |ev| {
            ev.alloc_native(make_native(Manager::default()))
        })
    }

    fn account_arg(&mut self, args: &[EvalValue], i: usize) -> EvalResult<Account> {
        let v = arg(args, i);
        if v.is_null() {
            return self.throw_java(IAE, Some("account is null"));
        }
        match self.native_of::<Account>(&v) {
            Some(h) => with::<Account, _>(&h, |a| a.clone()),
            None => refuse(Reason::Unmodelled, "Account argument"),
        }
    }

    /// The `String` argument `i`; `null` throws with its name, `what`.
    fn account_text(&mut self, args: &[EvalValue], i: usize, what: &str) -> EvalResult<String> {
        match self.read_str_opt(&arg(args, i))? {
            Some(text) => Ok(text),
            None => self.throw_java(IAE, Some(&format!("{what} is null"))),
        }
    }

    fn opt_text(&mut self, text: Option<String>) -> Handled {
        match text {
            Some(text) => self.alloc_str(&text).map(Some),
            None => Ok(Some(EvalValue::Null)),
        }
    }

    /// The accounts of type `kind`, or all of them.
    fn account_array(&mut self, h: &NativeHandle, kind: Option<&str>) -> EvalResult<EvalValue> {
        let found: Vec<Account> = with::<Manager, _>(h, |m| {
            let all = m.0.iter().map(|s| &s.account);
            all.filter(|a| kind.is_none_or(|k| k == a.kind))
                .cloned()
                .collect()
        })?;
        self.charge(found.len() as u64)?;
        let mut items = Vec::with_capacity(found.len());
        for account in found {
            items.push(self.alloc_native(make_native(account))?);
        }
        self.heap
            .array("[Landroid/accounts/Account;", ArrData::L(items))
    }

    /// The `userdata` of `addAccountExplicitly`, of which the system keeps the strings.
    fn account_user_data(&mut self, bundle: &EvalValue) -> EvalResult<BTreeMap<String, String>> {
        let mut out = BTreeMap::new();
        if bundle.is_null() {
            return Ok(out);
        }
        let Some(AndroidObj::Bundle(map)) = self.android_obj(bundle) else {
            return refuse(Reason::Unmodelled, "account userdata");
        };
        let map = map.clone();
        self.charge(map.len() as u64)?;
        for (key, value) in map {
            let text = matches!(&value, EvalValue::Ref(id)
                if matches!(self.heap.get(*id), Some(Obj::Str(_))));
            if text {
                put(&mut out, key, self.read_str_opt(&value)?);
            }
        }
        Ok(out)
    }
}

fn account_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    _: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    ev.charge(1)?;
    let mut texts = [String::new(), String::new()];
    for (i, (what, slot)) in ["name", "type"].iter().zip(&mut texts).enumerate() {
        let text = ev.read_str_opt(&arg(args, i + 1))?;
        match text {
            Some(text) if !text.is_empty() => *slot = text,
            other => {
                let other = other.unwrap_or_else(|| "null".to_owned());
                let msg = format!("the {what} must not be empty: {other}");
                return ev.throw_java(IAE, Some(&msg));
            }
        }
    }
    let [name, kind] = texts;
    ev.init_native_obj(recv, make_native(Account { name, kind }))
}

fn account_field(
    ev: &mut Evaluator<'_, '_>,
    h: &NativeHandle,
    name: &str,
    _: &str,
) -> EvalResult<Option<EvalValue>> {
    let text = with::<Account, _>(h, |a| {
        if name == "name" { &a.name } else { &a.kind }.clone()
    })?;
    ev.alloc_str(&text).map(Some)
}

class! {
    ACCOUNT = "Landroid/accounts/Account;" extends "Ljava/lang/Object;" implements ["Landroid/os/Parcelable;"];
    new "(Ljava/lang/String;Ljava/lang/String;)V" => account_init;
    iget "name" "Ljava/lang/String;" => account_field;
    iget "type" "Ljava/lang/String;" => account_field;
    fn "describeContents" "()I" => |ev, _, _, _, _, _| {
        ev.charge(1)?;
        super::support::ret_int(0)
    };
}

fn manager_call(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1 + with::<Manager, _>(h, |m| m.0.len())? as u64)?;
    match name {
        "getAccounts" => ev.account_array(h, None).map(Some),
        "getAccountsByType" | "getAccountsByTypeForPackage" => {
            let kind = ev.read_str_opt(&arg(args, 1))?;
            ev.account_array(h, kind.as_deref()).map(Some)
        }
        "addAccountExplicitly" => {
            let account = ev.account_arg(args, 1)?;
            let password = ev.read_str_opt(&arg(args, 2))?;
            let user_data = ev.account_user_data(&arg(args, 3))?;
            ret_bool(with::<Manager, _>(h, |m| {
                let new = m.find(&account).is_none();
                if new {
                    m.0.push(Stored {
                        account,
                        password,
                        user_data,
                        tokens: BTreeMap::new(),
                    });
                }
                new
            })?)
        }
        "removeAccountExplicitly" => {
            let account = ev.account_arg(args, 1)?;
            ret_bool(with::<Manager, _>(h, |m| m.remove(&account))?)
        }
        "getPassword" => {
            let account = ev.account_arg(args, 1)?;
            let text = with::<Manager, _>(h, |m| m.find(&account)?.password.clone())?;
            ev.opt_text(text)
        }
        // A new password makes the tokens of the account invalid.
        "setPassword" | "clearPassword" => {
            let account = ev.account_arg(args, 1)?;
            let password = ev.read_str_opt(&arg(args, 2))?;
            with::<Manager, _>(h, |m| {
                if let Some(s) = m.find(&account) {
                    s.password = password;
                    s.tokens.clear();
                }
            })?;
            void()
        }
        "getUserData" => {
            let account = ev.account_arg(args, 1)?;
            let key = ev.account_text(args, 2, "key")?;
            let text = with::<Manager, _>(h, |m| m.find(&account)?.user_data.get(&key).cloned())?;
            ev.opt_text(text)
        }
        "setUserData" => {
            let account = ev.account_arg(args, 1)?;
            let key = ev.account_text(args, 2, "key")?;
            let value = ev.read_str_opt(&arg(args, 3))?;
            with::<Manager, _>(h, |m| {
                if let Some(s) = m.find(&account) {
                    put(&mut s.user_data, key, value);
                }
            })?;
            void()
        }
        // `blockingGetAuthToken` gives `null` when no token can be fetched.
        "peekAuthToken" | "blockingGetAuthToken" => {
            let account = ev.account_arg(args, 1)?;
            let kind = ev.account_text(args, 2, "authTokenType")?;
            let text = with::<Manager, _>(h, |m| m.find(&account)?.tokens.get(&kind).cloned())?;
            ev.opt_text(text)
        }
        "setAuthToken" => {
            let account = ev.account_arg(args, 1)?;
            let kind = ev.account_text(args, 2, "authTokenType")?;
            let token = ev.read_str_opt(&arg(args, 3))?;
            with::<Manager, _>(h, |m| {
                if let Some(s) = m.find(&account) {
                    put(&mut s.tokens, kind, token);
                }
            })?;
            void()
        }
        "invalidateAuthToken" => {
            let kind = ev.account_text(args, 1, "accountType")?;
            if let Some(token) = ev.read_str_opt(&arg(args, 2))? {
                with::<Manager, _>(h, |m| {
                    for s in m.0.iter_mut().filter(|s| s.account.kind == kind) {
                        s.tokens.retain(|_, t| *t != token);
                    }
                })?;
            }
            void()
        }
        _ => refuse(Reason::Unmodelled, "AccountManager member"),
    }
}

/// The members that give an `AccountManagerFuture`; their callback and `Handler` come last.
fn manager_async(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    desc: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1 + with::<Manager, _>(h, |m| m.0.len())? as u64)?;
    let result = match name {
        "getAuthToken" => {
            let account = ev.account_arg(args, 1)?;
            let kind = ev.account_text(args, 2, "authTokenType")?;
            let token = with::<Manager, _>(h, |m| m.find(&account)?.tokens.get(&kind).cloned())?;
            let Some(token) = token else {
                return refuse(Reason::Unmodelled, "auth token of an account authenticator");
            };
            let mut map = BTreeMap::new();
            for (key, text) in [
                ("authAccount", &account.name),
                ("accountType", &account.kind),
                ("authtoken", &token),
            ] {
                map.insert(key.to_owned(), ev.alloc_str(text)?);
            }
            ev.alloc_android_obj("Landroid/os/Bundle;", AndroidObj::Bundle(map))?
        }
        // An authenticator allows the removal unless the app overrides it.
        "removeAccount" => {
            let account = ev.account_arg(args, 1)?;
            with::<Manager, _>(h, |m| m.remove(&account))?;
            let yes = EvalValue::Ref(ev.heap.alloc(Obj::Boxed(BoxKind::Boolean, 1))?);
            if desc.contains("Landroid/app/Activity;") {
                let map = BTreeMap::from([("booleanResult".to_owned(), yes)]);
                ev.alloc_android_obj("Landroid/os/Bundle;", AndroidObj::Bundle(map))?
            } else {
                yes
            }
        }
        _ => {
            let kind = ev.account_text(args, 1, "type")?;
            let features = arg(args, 2);
            let found = ev.account_array(h, Some(&kind))?;
            let asks = !features.is_null() && ev.array_len(&features)? > 0;
            if asks && ev.array_len(&found)? > 0 {
                return refuse(Reason::Unmodelled, "features of an account");
            }
            found
        }
    };
    let callback = args.len().checked_sub(2).map(|i| arg(args, i));
    if callback.is_some_and(|c| !c.is_null()) {
        return refuse(Reason::Unmodelled, "AccountManagerCallback");
    }
    ev.alloc_native(make_native(Done(result))).map(Some)
}

class! {
    ACCOUNT_MANAGER = "Landroid/accounts/AccountManager;" extends "Ljava/lang/Object;" implements [];
    static "get" "(Landroid/content/Context;)Landroid/accounts/AccountManager;" => |ev, _, _, _, args| {
        ev.charge(1)?;
        let context = arg(args, 0);
        if context.is_null() {
            return ev.throw_java(IAE, Some("context is null"));
        }
        // A context without an object is the app's own.
        if matches!(context, EvalValue::Opaque(_)) {
            return ev.account_manager().map(Some);
        }
        let service = ev.alloc_str("account")?;
        let desc = "(Ljava/lang/String;)Ljava/lang/Object;";
        ev.java_call(&context, "getSystemService", desc, &[service])
    };
    fn "getAccounts" "()[Landroid/accounts/Account;" => manager_call;
    fn "getAccountsByType" "(Ljava/lang/String;)[Landroid/accounts/Account;" => manager_call;
    fn "getAccountsByTypeForPackage" "(Ljava/lang/String;Ljava/lang/String;)[Landroid/accounts/Account;" => manager_call;
    fn "addAccountExplicitly" "(Landroid/accounts/Account;Ljava/lang/String;Landroid/os/Bundle;)Z" => manager_call;
    fn "removeAccountExplicitly" "(Landroid/accounts/Account;)Z" => manager_call;
    fn "getPassword" "(Landroid/accounts/Account;)Ljava/lang/String;" => manager_call;
    fn "setPassword" "(Landroid/accounts/Account;Ljava/lang/String;)V" => manager_call;
    fn "clearPassword" "(Landroid/accounts/Account;)V" => manager_call;
    fn "getUserData" | "peekAuthToken" "(Landroid/accounts/Account;Ljava/lang/String;)Ljava/lang/String;" => manager_call;
    fn "setUserData" | "setAuthToken" "(Landroid/accounts/Account;Ljava/lang/String;Ljava/lang/String;)V" => manager_call;
    fn "blockingGetAuthToken" "(Landroid/accounts/Account;Ljava/lang/String;Z)Ljava/lang/String;" => manager_call;
    fn "invalidateAuthToken" "(Ljava/lang/String;Ljava/lang/String;)V" => manager_call;
    fn "getAuthToken" "(Landroid/accounts/Account;Ljava/lang/String;Landroid/os/Bundle;Landroid/app/Activity;Landroid/accounts/AccountManagerCallback;Landroid/os/Handler;)Landroid/accounts/AccountManagerFuture;" => manager_async;
    fn "getAuthToken" "(Landroid/accounts/Account;Ljava/lang/String;Landroid/os/Bundle;ZLandroid/accounts/AccountManagerCallback;Landroid/os/Handler;)Landroid/accounts/AccountManagerFuture;" => manager_async;
    fn "removeAccount" "(Landroid/accounts/Account;Landroid/accounts/AccountManagerCallback;Landroid/os/Handler;)Landroid/accounts/AccountManagerFuture;" => manager_async;
    fn "removeAccount" "(Landroid/accounts/Account;Landroid/app/Activity;Landroid/accounts/AccountManagerCallback;Landroid/os/Handler;)Landroid/accounts/AccountManagerFuture;" => manager_async;
    fn "getAccountsByTypeAndFeatures" "(Ljava/lang/String;[Ljava/lang/String;Landroid/accounts/AccountManagerCallback;Landroid/os/Handler;)Landroid/accounts/AccountManagerFuture;" => manager_async;
}

fn future_call(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    match name {
        "getResult" => with::<Done, _>(h, |d| Some(d.0.clone())),
        // `cancel` and `isCancelled` are false for a result that is there.
        _ => ret_bool(name == "isDone"),
    }
}

class! {
    ACCOUNT_FUTURE = "Landroid/accounts/AccountManager$AmsTask;" extends "Ljava/lang/Object;" implements ["Landroid/accounts/AccountManagerFuture;"];
    fn "getResult" "()Ljava/lang/Object;" => future_call;
    fn "getResult" "(JLjava/util/concurrent/TimeUnit;)Ljava/lang/Object;" => future_call;
    fn "isDone" | "isCancelled" "()Z" => future_call;
    fn "cancel" "(Z)Z" => future_call;
}

pub static ALL_CLASSES: &[&ClassDef] = &[&ACCOUNT, &ACCOUNT_MANAGER, &ACCOUNT_FUTURE];

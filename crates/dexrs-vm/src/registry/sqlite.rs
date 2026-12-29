//! `SQLiteOpenHelper`, and as much of `SQLiteDatabase` as opening one takes. There is no SQL
//! engine: statements that change the database are accepted, and whatever would read the
//! result of one is refused.

use super::ClassDef;
use super::NativeHandle;
use super::builtins::make_native;
use super::support::{Handled, IAE, ISE, arg, int, lost_state, ret_bool, ret_int, void, with};
use crate::eval::Evaluator;
use crate::refusal::{EvalResult, Reason, refuse};
use crate::value::{EvalValue, ObjId};

const ON_DB: &str = "(Landroid/database/sqlite/SQLiteDatabase;)V";
const ON_DB_VERSIONS: &str = "(Landroid/database/sqlite/SQLiteDatabase;II)V";

/// A `SQLiteOpenHelper`.
#[derive(Debug)]
pub struct OpenHelper {
    context: EvalValue,
    /// `None` for a database in memory.
    name: Option<String>,
    version: i32,
    db: EvalValue,
    initializing: bool,
}

native_object!(OpenHelper, _s => "Landroid/database/sqlite/SQLiteOpenHelper;");

/// A connection to a database.
#[derive(Debug)]
pub struct Database {
    /// `None` for a database in memory.
    path: Option<String>,
    open: bool,
    version: i32,
    /// The version to go back to when the outermost transaction fails.
    before: i32,
    /// The open transactions, the innermost last.
    transactions: Vec<Transaction>,
}

/// One level of nested transactions.
#[derive(Debug, Default)]
struct Transaction {
    successful: bool,
    child_failed: bool,
}

native_object!(Database, _s => "Landroid/database/sqlite/SQLiteDatabase;",
    fn to_java_string(&self) -> Option<String> {
        Some(format!("SQLiteDatabase: {}", self.label()))
    }
);

impl Database {
    fn label(&self) -> &str {
        self.path.as_deref().unwrap_or(":memory:")
    }
}

/// The result of a query, which is not known.
#[derive(Debug)]
pub struct QueryCursor {
    closed: bool,
}

native_object!(QueryCursor, _s => "Landroid/database/sqlite/SQLiteCursor;");

fn helper_init(
    ev: &mut Evaluator<'_, '_>,
    recv: &EvalValue,
    _: &str,
    args: &[EvalValue],
) -> EvalResult<()> {
    ev.charge(1)?;
    let version = int(args, 4)?;
    if version < 1 {
        let msg = format!("Version must be >= 1, was {version}");
        return ev.throw_java(IAE, Some(&msg));
    }
    let name = ev.read_str_opt(&arg(args, 2))?;
    ev.init_native_obj(
        recv,
        make_native(OpenHelper {
            context: arg(args, 1),
            name,
            version,
            db: EvalValue::Null,
            initializing: false,
        }),
    )
}

fn get_database(
    ev: &mut Evaluator<'_, '_>,
    id: ObjId,
    h: &NativeHandle,
    _: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let current = with::<OpenHelper, _>(h, |o| o.db.clone())?;
    if let Some(db) = ev.native_of::<Database>(&current) {
        if with::<Database, _>(&db, |d| d.open)? {
            return Ok(Some(current));
        }
    }
    let (busy, context, name, version) = with::<OpenHelper, _>(h, |o| {
        let busy = std::mem::replace(&mut o.initializing, true);
        (busy, o.context.clone(), o.name.clone(), o.version)
    })?;
    if busy {
        return ev.throw_java(ISE, Some("getDatabase called recursively"));
    }
    let opened = ev
        .open_database(&context, name.as_deref())
        .and_then(|(value, db)| {
            let ready = ev.prepare_database(&EvalValue::Ref(id), version, &value, &db);
            if ready.is_err() {
                with::<Database, _>(&db, |d| d.open = false)?;
            }
            ready.map(|()| value)
        });
    with::<OpenHelper, _>(h, |o| {
        o.initializing = false;
        o.db = opened.clone().unwrap_or(EvalValue::Null);
    })?;
    opened.map(Some)
}

impl Evaluator<'_, '_> {
    /// Where the app's database `name` is, which may be a path.
    pub(crate) fn database_path(&self, name: &str) -> String {
        if name.starts_with('/') {
            return name.to_owned();
        }
        let package = self.effective_package_name();
        format!("/data/user/0/{package}/databases/{name}")
    }

    /// Opens the database `name` of the app, which is created if it is not there.
    fn open_database(
        &mut self,
        context: &EvalValue,
        name: Option<&str>,
    ) -> EvalResult<(EvalValue, NativeHandle)> {
        let mut version = 0;
        let mut path = None;
        if let Some(name) = name {
            let file = if matches!(context, EvalValue::Opaque(_)) {
                self.database_path(name)
            } else {
                let text = self.alloc_str(name)?;
                let desc = "(Ljava/lang/String;)Ljava/io/File;";
                let file = self.java_call(context, "getDatabasePath", desc, &[text])?;
                let file = file.unwrap_or(EvalValue::Null);
                let path = self.java_call(&file, "getPath", "()Ljava/lang/String;", &[])?;
                self.read_str_req(&path.unwrap_or(EvalValue::Null), "database path")?
            };
            let file = self.resolve_vfs_path(&file);
            let sb = self.sandbox.as_mut().ok_or_else(lost_state)?;
            if sb.vfs.exists(&file) {
                version = match sb.android.databases.get(&file) {
                    Some(&v) => v,
                    None if sb.vfs.length(&file) == 0 => 0,
                    None => return refuse(Reason::Unmodelled, "contents of a database file"),
                };
            } else {
                sb.vfs.write_bytes(&file, &[], false)?;
            }
            sb.android.databases.insert(file.clone(), version);
            path = Some(file);
        }
        let db = make_native(Database {
            path,
            open: true,
            version,
            before: version,
            transactions: Vec::new(),
        });
        let value = self.alloc_native(std::rc::Rc::clone(&db))?;
        Ok((value, db))
    }

    /// Has the helper `this` configure the open database and bring it to `version`.
    fn prepare_database(
        &mut self,
        this: &EvalValue,
        version: i32,
        value: &EvalValue,
        db: &NativeHandle,
    ) -> EvalResult<()> {
        let only = std::slice::from_ref(value);
        self.java_call(this, "onConfigure", ON_DB, only)?;
        let old = with::<Database, _>(db, |d| d.version)?;
        if old != version {
            self.begin_transaction(db)?;
            let changed = if old == 0 {
                self.java_call(this, "onCreate", ON_DB, only)
            } else {
                let name = if old > version {
                    "onDowngrade"
                } else {
                    "onUpgrade"
                };
                let (old, new) = (EvalValue::I32(old), EvalValue::I32(version));
                self.java_call(this, name, ON_DB_VERSIONS, &[value.clone(), old, new])
            };
            if changed.is_ok() {
                self.set_database_version(db, version)?;
                self.mark_successful(db)?;
            }
            // The app's exception counts, not one about a transaction it ended itself.
            if let Err(e) = changed {
                self.finish_transaction(db)?;
                return Err(e);
            }
            self.end_transaction(db)?;
        }
        self.java_call(this, "onOpen", ON_DB, only)?;
        Ok(())
    }

    /// Throws unless `db` is open.
    fn check_open(&mut self, db: &NativeHandle) -> EvalResult<()> {
        let closed = with::<Database, _>(db, |d| (!d.open).then(|| d.label().to_owned()))?;
        match closed {
            Some(label) => {
                let msg =
                    format!("attempt to re-open an already-closed object: SQLiteDatabase: {label}");
                self.throw_java(ISE, Some(&msg))
            }
            None => Ok(()),
        }
    }

    /// Throws if the current transaction was already marked as successful.
    fn check_not_marked(&mut self, db: &NativeHandle) -> EvalResult<()> {
        if with::<Database, _>(db, |d| d.transactions.last().is_some_and(|t| t.successful))? {
            return self.throw_java(
                ISE,
                Some(
                    "Cannot perform this operation because the transaction has already been \
                     marked successful.  The only thing you can do now is call endTransaction().",
                ),
            );
        }
        Ok(())
    }

    fn check_in_transaction(&mut self, db: &NativeHandle) -> EvalResult<()> {
        if with::<Database, _>(db, |d| d.transactions.is_empty())? {
            return self.throw_java(
                ISE,
                Some("Cannot perform this operation because there is no current transaction."),
            );
        }
        Ok(())
    }

    fn begin_transaction(&mut self, db: &NativeHandle) -> EvalResult<()> {
        self.check_not_marked(db)?;
        with::<Database, _>(db, |d| {
            if d.transactions.is_empty() {
                d.before = d.version;
            }
            d.transactions.push(Transaction::default());
        })
    }

    fn mark_successful(&mut self, db: &NativeHandle) -> EvalResult<()> {
        self.check_in_transaction(db)?;
        self.check_not_marked(db)?;
        with::<Database, _>(db, |d| {
            if let Some(t) = d.transactions.last_mut() {
                t.successful = true;
            }
        })
    }

    fn end_transaction(&mut self, db: &NativeHandle) -> EvalResult<()> {
        self.check_in_transaction(db)?;
        self.finish_transaction(db)
    }

    /// Ends the current transaction if there is one.
    fn finish_transaction(&mut self, db: &NativeHandle) -> EvalResult<()> {
        let version = with::<Database, _>(db, |d| {
            let ended = d.transactions.pop()?;
            let good = ended.successful && !ended.child_failed;
            if let Some(outer) = d.transactions.last_mut() {
                outer.child_failed |= !good;
                return None;
            }
            if !good {
                d.version = d.before;
            }
            Some(d.version)
        })?;
        match version {
            Some(version) => self.store_database_version(db, version),
            None => Ok(()),
        }
    }

    fn set_database_version(&mut self, db: &NativeHandle, version: i32) -> EvalResult<()> {
        let pending = with::<Database, _>(db, |d| {
            d.version = version;
            !d.transactions.is_empty()
        })?;
        if pending {
            return Ok(());
        }
        self.store_database_version(db, version)
    }

    fn store_database_version(&mut self, db: &NativeHandle, version: i32) -> EvalResult<()> {
        if let Some(path) = with::<Database, _>(db, |d| d.path.clone())? {
            let sb = self.sandbox.as_mut().ok_or_else(lost_state)?;
            sb.android.databases.insert(path, version);
        }
        Ok(())
    }
}

class! {
    /// `android.database.sqlite.SQLiteOpenHelper`, for what apps derive from it.
    OPEN_HELPER = "Landroid/database/sqlite/SQLiteOpenHelper;" extends "Ljava/lang/Object;"
        implements ["Ljava/lang/AutoCloseable;"];
    new "(Landroid/content/Context;Ljava/lang/String;Landroid/database/sqlite/SQLiteDatabase$CursorFactory;I)V"
        => helper_init;
    new "(Landroid/content/Context;Ljava/lang/String;Landroid/database/sqlite/SQLiteDatabase$CursorFactory;ILandroid/database/DatabaseErrorHandler;)V"
        => helper_init;
    fn "getDatabaseName" "()Ljava/lang/String;" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        match with::<OpenHelper, _>(h, |o| o.name.clone())? {
            Some(name) => ev.alloc_str(&name).map(Some),
            None => Ok(Some(EvalValue::Null)),
        }
    };
    fn "getWritableDatabase" | "getReadableDatabase" "()Landroid/database/sqlite/SQLiteDatabase;"
        => get_database;
    fn "close" "()V" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        let (busy, db) = with::<OpenHelper, _>(h, |o| (o.initializing, o.db.clone()))?;
        if busy {
            return ev.throw_java(ISE, Some("Closed during initialization"));
        }
        if let Some(db) = ev.native_of::<Database>(&db) {
            with::<Database, _>(&db, |d| d.open = false)?;
        }
        with::<OpenHelper, _>(h, |o| o.db = EvalValue::Null)?;
        void()
    };
    fn "onConfigure" | "onOpen" "(Landroid/database/sqlite/SQLiteDatabase;)V"
        => |ev, _, _, _, _, _| {
            ev.charge(1)?;
            void()
        };
    fn "onDowngrade" "(Landroid/database/sqlite/SQLiteDatabase;II)V" => |ev, _, _, _, _, args| {
        ev.charge(1)?;
        let msg = format!(
            "Can't downgrade database from version {} to {}",
            int(args, 2)?,
            int(args, 3)?
        );
        ev.throw_java("Landroid/database/sqlite/SQLiteException;", Some(&msg))
    };
}

fn transaction_call(
    ev: &mut Evaluator<'_, '_>,
    _: ObjId,
    h: &NativeHandle,
    name: &str,
    _: &str,
    _: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    ev.check_open(h)?;
    match name {
        "inTransaction" => {
            return ret_bool(with::<Database, _>(h, |d| !d.transactions.is_empty())?);
        }
        "setTransactionSuccessful" => ev.mark_successful(h)?,
        "endTransaction" => ev.end_transaction(h)?,
        _ => ev.begin_transaction(h)?,
    }
    void()
}

class! {
    /// `android.database.sqlite.SQLiteDatabase`, without its data.
    DATABASE = "Landroid/database/sqlite/SQLiteDatabase;"
        extends "Landroid/database/sqlite/SQLiteClosable;" implements [];
    fn "isOpen" "()Z" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        ret_bool(with::<Database, _>(h, |d| d.open)?)
    };
    fn "isReadOnly" "()Z" => |ev, _, _, _, _, _| {
        ev.charge(1)?;
        ret_bool(false)
    };
    fn "getPath" "()Ljava/lang/String;" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        let path = with::<Database, _>(h, |d| d.label().to_owned())?;
        ev.alloc_str(&path).map(Some)
    };
    fn "close" "()V" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        with::<Database, _>(h, |d| d.open = false)?;
        void()
    };
    fn "getVersion" "()I" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        ev.check_open(h)?;
        ret_int(with::<Database, _>(h, |d| d.version)?)
    };
    fn "setVersion" "(I)V" => |ev, _, h, _, _, args| {
        ev.charge(1)?;
        ev.check_open(h)?;
        ev.set_database_version(h, int(args, 1)?)?;
        void()
    };
    fn "inTransaction" "()Z" => transaction_call;
    fn "beginTransaction" | "beginTransactionNonExclusive" | "setTransactionSuccessful"
        | "endTransaction" "()V" => transaction_call;
    fn "setForeignKeyConstraintsEnabled" "(Z)V" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        ev.check_open(h)?;
        if with::<Database, _>(h, |d| !d.transactions.is_empty())? {
            return ev.throw_java(
                ISE,
                Some("Foreign Key Constraints cannot be enabled or disabled while in a transaction"),
            );
        }
        void()
    };
    fn "execSQL" "(Ljava/lang/String;)V" => |ev, _, h, _, _, args| {
        ev.charge(1)?;
        ev.check_open(h)?;
        let sql = ev.read_str_req(&arg(args, 1), "SQLiteDatabase.execSQL(null)")?;
        let verb = sql.split_whitespace().next().unwrap_or_default();
        // The rest could change the version, or what a transaction covers.
        if ["CREATE", "ALTER", "DROP", "INSERT", "UPDATE", "DELETE"]
            .iter()
            .any(|v| v.eq_ignore_ascii_case(verb))
        {
            return void();
        }
        refuse(Reason::Unmodelled, "SQLiteDatabase.execSQL of this statement")
    };
    // The query runs when the cursor is first read, which is refused.
    fn "rawQuery" "(Ljava/lang/String;[Ljava/lang/String;)Landroid/database/Cursor;"
        => |ev, _, h, _, _, _| {
            ev.charge(1)?;
            ev.check_open(h)?;
            ev.alloc_native(make_native(QueryCursor { closed: false })).map(Some)
        };
}

class! {
    CURSOR = "Landroid/database/sqlite/SQLiteCursor;"
        extends "Landroid/database/AbstractWindowedCursor;" implements [];
    fn "close" "()V" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        with::<QueryCursor, _>(h, |c| c.closed = true)?;
        void()
    };
    fn "isClosed" "()Z" => |ev, _, h, _, _, _| {
        ev.charge(1)?;
        ret_bool(with::<QueryCursor, _>(h, |c| c.closed)?)
    };
}

pub static ALL_CLASSES: &[&ClassDef] = &[&OPEN_HELPER, &DATABASE, &CURSOR];

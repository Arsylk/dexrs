# See Rb.smali: RbGet implements Supplier<String> with the erased `Object get()` returning a
# field R8 erased to Object: it prints `String get()` returning `(String) this.v`.
.class public final Lt/RbGet;
.super Ljava/lang/Object;
.implements Ljava/util/function/Supplier;

.annotation system Ldalvik/annotation/Signature;
    value = {
        "Ljava/lang/Object;",
        "Ljava/util/function/Supplier<",
        "Ljava/lang/String;",
        ">;"
    }
.end annotation

.field public v:Ljava/lang/Object;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public final get()Ljava/lang/Object;
    .registers 2
    iget-object v0, p0, Lt/RbGet;->v:Ljava/lang/Object;
    return-object v0
.end method

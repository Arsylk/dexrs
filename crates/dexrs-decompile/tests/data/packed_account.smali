# `fx.kotlin.basics.Account` of `kotlin-basics.dex`, as a packer and an obfuscator leave it: the
# field of the property `balance` is named `initial` (its metadata signature says so), and
# `deposit` and `getId` are native although the metadata describes ordinary members. `call` and
# `format` pass `null` to a vararg.
.class public final Lfx/kotlin/basics/Account;
.super Ljava/lang/Object;
.source "Basics.kt"
# annotations
.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000(\n\u0002\u0018\u0002\n\u0002\u0010\u0000\n\u0000\n\u0002\u0010\u0008\n\u0000\n\u0002\u0010\t\n\u0002\u0008\u0008\n\u0002\u0010\u000e\n\u0002\u0008\u0006\n\u0002\u0010\u000b\n\u0002\u0008\u0003\u0018\u00002\u00020\u0001B\u0017\u0012\u0006\u0010\u0002\u001a\u00020\u0003\u0012\u0006\u0010\u0004\u001a\u00020\u0005\u00a2\u0006\u0004\u0008\u0006\u0010\u0007J\u000e\u0010\u0017\u001a\u00020\u00052\u0006\u0010\u0018\u001a\u00020\u0005R\u0011\u0010\u0002\u001a\u00020\u0003\u00a2\u0006\u0008\n\u0000\u001a\u0004\u0008\u0008\u0010\tR \u0010\u000b\u001a\u00020\u00052\u0006\u0010\n\u001a\u00020\u0005@BX\u0086\u000e\u00a2\u0006\n\n\u0002\u0008\u0004\u001a\u0004\u0008\u000c\u0010\rR&\u0010\u000f\u001a\u00020\u000e2\u0006\u0010\n\u001a\u00020\u000e8F@FX\u0086\u000e\u00a2\u0006\u000e\n\u0000\u001a\u0004\u0008\u0010\u0010\u0011\"\u0004\u0008\u0012\u0010\u0013R\u0011\u0010\u0014\u001a\u00020\u00158F\u00a2\u0006\u0006\u001a\u0004\u0008\u0014\u0010\u0016"
    }
    d2 = {
        "Lfx/kotlin/basics/Account;",
        "",
        "id",
        "",
        "initial",
        "",
        "<init>",
        "(IJ)V",
        "getId",
        "()I",
        "value",
        "balance",
        "getBalance",
        "()J",
        "",
        "label",
        "getLabel",
        "()Ljava/lang/String;",
        "setLabel",
        "(Ljava/lang/String;)V",
        "isEmpty",
        "",
        "()Z",
        "deposit",
        "amount"
    }
    k = 0x1
    mv = {
        0x2,
        0x4,
        0x0
    }
    xi = 0x30
.end annotation
# instance fields
.field private initial:J
.field private final id:I
.field private label:Ljava/lang/String;
# direct methods
.method public constructor <init>(IJ)V
    .registers 5
    .param p1, "id"    # I
    .param p2, "initial"    # J
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput p1, p0, Lfx/kotlin/basics/Account;->id:I
    iput-wide p2, p0, Lfx/kotlin/basics/Account;->initial:J
    const-string v0, "acct"
    iput-object v0, p0, Lfx/kotlin/basics/Account;->label:Ljava/lang/String;
    return-void
.end method
# virtual methods
.method public final native deposit(J)J
.end method
.method public final getBalance()J
    .registers 3
    iget-wide v0, p0, Lfx/kotlin/basics/Account;->initial:J
    return-wide v0
.end method
.method public final native getId()I
.end method
.method public final getLabel()Ljava/lang/String;
    .registers 3
    iget-object v0, p0, Lfx/kotlin/basics/Account;->label:Ljava/lang/String;
    sget-object v1, Ljava/util/Locale;->ROOT:Ljava/util/Locale;
    invoke-virtual {v0, v1}, Ljava/lang/String;->toUpperCase(Ljava/util/Locale;)Ljava/lang/String;
    move-result-object v0
    const-string v1, "toUpperCase(...)"
    invoke-static {v0, v1}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullExpressionValue(Ljava/lang/Object;Ljava/lang/String;)V
    return-object v0
.end method
.method public final isEmpty()Z
    .registers 5
    iget-wide v0, p0, Lfx/kotlin/basics/Account;->initial:J
    const-wide/16 v2, 0x0
    cmp-long v0, v0, v2
    if-nez v0, :cond_0
    const/4 v0, 0x1
    goto :goto_0
    :cond_0
    const/4 v0, 0x0
    :goto_0
    return v0
.end method
.method public final setLabel(Ljava/lang/String;)V
    .registers 3
    .param p1, "value"    # Ljava/lang/String;
    const-string v0, "value"
    invoke-static {p1, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V
    move-object v0, p1
    check-cast v0, Ljava/lang/CharSequence;
    invoke-static {v0}, Lkotlin/text/StringsKt;->trim(Ljava/lang/CharSequence;)Ljava/lang/CharSequence;
    move-result-object v0
    invoke-virtual {v0}, Ljava/lang/Object;->toString()Ljava/lang/String;
    move-result-object v0
    iput-object v0, p0, Lfx/kotlin/basics/Account;->label:Ljava/lang/String;
    return-void
.end method

.method public final call(Ljava/lang/Class;)Ljava/lang/Object;
    .registers 5
    const-string v0, "get"
    const/4 v1, 0x0
    invoke-virtual {p1, v0, v1}, Ljava/lang/Class;->getMethod(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;
    move-result-object v0
    invoke-virtual {v0, v1, v1}, Ljava/lang/reflect/Method;->invoke(Ljava/lang/Object;[Ljava/lang/Object;)Ljava/lang/Object;
    move-result-object v0
    return-object v0
.end method
.method public final format()Ljava/lang/String;
    .registers 3
    const-string v0, "x"
    const/4 v1, 0x0
    invoke-static {v0, v1}, Ljava/lang/String;->format(Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

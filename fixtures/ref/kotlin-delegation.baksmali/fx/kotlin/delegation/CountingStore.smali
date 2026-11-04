.class public final Lfx/kotlin/delegation/CountingStore;
.super Ljava/lang/Object;
.source "Delegation.kt"

# interfaces
.implements Lfx/kotlin/delegation/Store;


# annotations
.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\"\n\u0002\u0018\u0002\n\u0002\u0018\u0002\n\u0002\u0008\u0004\n\u0002\u0010\u0008\n\u0002\u0008\u0004\n\u0002\u0010\u0002\n\u0000\n\u0002\u0010\u000e\n\u0002\u0008\u0004\u0018\u00002\u00020\u0001B\u000f\u0012\u0006\u0010\u0002\u001a\u00020\u0001\u00a2\u0006\u0004\u0008\u0003\u0010\u0004J\u0018\u0010\n\u001a\u00020\u000b2\u0006\u0010\u000c\u001a\u00020\r2\u0006\u0010\u0005\u001a\u00020\u0006H\u0016J\u0018\u0010\u000e\u001a\u0004\u0018\u00010\u00062\u0006\u0010\u000c\u001a\u00020\rH\u0096\u0001\u00a2\u0006\u0002\u0010\u000fR\u000e\u0010\u0002\u001a\u00020\u0001X\u0082\u0004\u00a2\u0006\u0002\n\u0000R\u001e\u0010\u0007\u001a\u00020\u00062\u0006\u0010\u0005\u001a\u00020\u0006@BX\u0086\u000e\u00a2\u0006\u0008\n\u0000\u001a\u0004\u0008\u0008\u0010\tR\u0012\u0010\u0010\u001a\u00020\u0006X\u0096\u0005\u00a2\u0006\u0006\u001a\u0004\u0008\u0011\u0010\t"
    }
    d2 = {
        "Lfx/kotlin/delegation/CountingStore;",
        "Lfx/kotlin/delegation/Store;",
        "inner",
        "<init>",
        "(Lfx/kotlin/delegation/Store;)V",
        "value",
        "",
        "puts",
        "getPuts",
        "()I",
        "put",
        "",
        "key",
        "",
        "get",
        "(Ljava/lang/String;)Ljava/lang/Integer;",
        "size",
        "getSize"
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
.field private final inner:Lfx/kotlin/delegation/Store;

.field private puts:I


# direct methods
.method public constructor <init>(Lfx/kotlin/delegation/Store;)V
    .registers 3
    .param p1, "inner"    # Lfx/kotlin/delegation/Store;

    const-string v0, "inner"

    invoke-static {p1, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    .line 25
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput-object p1, p0, Lfx/kotlin/delegation/CountingStore;->inner:Lfx/kotlin/delegation/Store;

    return-void
.end method


# virtual methods
.method public get(Ljava/lang/String;)Ljava/lang/Integer;
    .registers 3

    const-string v0, "key"

    invoke-static {p1, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    iget-object v0, p0, Lfx/kotlin/delegation/CountingStore;->inner:Lfx/kotlin/delegation/Store;

    invoke-interface {v0, p1}, Lfx/kotlin/delegation/Store;->get(Ljava/lang/String;)Ljava/lang/Integer;

    move-result-object v0

    return-object v0
.end method

.method public final getPuts()I
    .registers 2

    .line 26
    iget v0, p0, Lfx/kotlin/delegation/CountingStore;->puts:I

    return v0
.end method

.method public getSize()I
    .registers 2

    iget-object v0, p0, Lfx/kotlin/delegation/CountingStore;->inner:Lfx/kotlin/delegation/Store;

    invoke-interface {v0}, Lfx/kotlin/delegation/Store;->getSize()I

    move-result v0

    return v0
.end method

.method public put(Ljava/lang/String;I)V
    .registers 4
    .param p1, "key"    # Ljava/lang/String;
    .param p2, "value"    # I

    const-string v0, "key"

    invoke-static {p1, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    .line 30
    iget v0, p0, Lfx/kotlin/delegation/CountingStore;->puts:I

    add-int/lit8 v0, v0, 0x1

    iput v0, p0, Lfx/kotlin/delegation/CountingStore;->puts:I

    .line 31
    iget-object v0, p0, Lfx/kotlin/delegation/CountingStore;->inner:Lfx/kotlin/delegation/Store;

    invoke-interface {v0, p1, p2}, Lfx/kotlin/delegation/Store;->put(Ljava/lang/String;I)V

    .line 32
    return-void
.end method

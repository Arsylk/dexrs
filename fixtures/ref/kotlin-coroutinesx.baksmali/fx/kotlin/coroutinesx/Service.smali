.class public final Lfx/kotlin/coroutinesx/Service;
.super Ljava/lang/Object;
.source "CoroutinesX.kt"


# annotations
.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u001c\n\u0002\u0018\u0002\n\u0002\u0010\u0000\n\u0002\u0008\u0003\n\u0002\u0010\u0002\n\u0000\n\u0002\u0010\u0008\n\u0000\n\u0002\u0018\u0002\u0018\u00002\u00020\u0001B\u0007\u00a2\u0006\u0004\u0008\u0002\u0010\u0003J\u0016\u0010\u0004\u001a\u00020\u00052\u0006\u0010\u0006\u001a\u00020\u00072\u0006\u0010\u0008\u001a\u00020\t"
    }
    d2 = {
        "Lfx/kotlin/coroutinesx/Service;",
        "",
        "<init>",
        "()V",
        "request",
        "",
        "x",
        "",
        "cb",
        "Lfx/kotlin/coroutinesx/Callback;"
    }
    k = 0x1
    mv = {
        0x2,
        0x4,
        0x0
    }
    xi = 0x30
.end annotation


# direct methods
.method public constructor <init>()V
    .registers 1

    .line 134
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method


# virtual methods
.method public final request(ILfx/kotlin/coroutinesx/Callback;)V
    .registers 4
    .param p1, "x"    # I
    .param p2, "cb"    # Lfx/kotlin/coroutinesx/Callback;

    const-string v0, "cb"

    invoke-static {p2, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    .line 136
    add-int/lit8 v0, p1, 0x64

    invoke-interface {p2, v0}, Lfx/kotlin/coroutinesx/Callback;->done(I)V

    .line 137
    return-void
.end method

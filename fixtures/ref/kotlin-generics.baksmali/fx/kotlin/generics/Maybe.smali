.class public abstract Lfx/kotlin/generics/Maybe;
.super Ljava/lang/Object;
.source "Generics.kt"


# annotations
.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lfx/kotlin/generics/Maybe$None;,
        Lfx/kotlin/generics/Maybe$Some;
    }
.end annotation

.annotation system Ldalvik/annotation/Signature;
    value = {
        "<T:",
        "Ljava/lang/Object;",
        ">",
        "Ljava/lang/Object;"
    }
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u0016\n\u0002\u0018\u0002\n\u0000\n\u0002\u0010\u0000\n\u0002\u0008\u0007\n\u0002\u0018\u0002\n\u0002\u0018\u0002\u00086\u0018\u0000*\u0006\u0008\u0000\u0010\u0001 \u00012\u00020\u0002:\u0002\u0008\tB\t\u0008\u0004\u00a2\u0006\u0004\u0008\u0003\u0010\u0004J\u0013\u0010\u0005\u001a\u00028\u00002\u0006\u0010\u0006\u001a\u00028\u0000\u00a2\u0006\u0002\u0010\u0007\u0082\u0001\u0002\n\u000b"
    }
    d2 = {
        "Lfx/kotlin/generics/Maybe;",
        "T",
        "",
        "<init>",
        "()V",
        "orElse",
        "default",
        "(Ljava/lang/Object;)Ljava/lang/Object;",
        "None",
        "Some",
        "Lfx/kotlin/generics/Maybe$None;",
        "Lfx/kotlin/generics/Maybe$Some;"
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
.method private constructor <init>()V
    .registers 1

    .line 68
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public synthetic constructor <init>(Lkotlin/jvm/internal/DefaultConstructorMarker;)V
    .registers 2

    invoke-direct {p0}, Lfx/kotlin/generics/Maybe;-><init>()V

    return-void
.end method


# virtual methods
.method public final orElse(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 3
    .param p1, "default"    # Ljava/lang/Object;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(TT;)TT;"
        }
    .end annotation

    .line 72
    nop

    .line 73
    sget-object v0, Lfx/kotlin/generics/Maybe$None;->INSTANCE:Lfx/kotlin/generics/Maybe$None;

    invoke-static {p0, v0}, Lkotlin/jvm/internal/Intrinsics;->areEqual(Ljava/lang/Object;Ljava/lang/Object;)Z

    move-result v0

    if-eqz v0, :cond_0

    move-object v0, p1

    goto :goto_0

    .line 74
    :cond_0
    instance-of v0, p0, Lfx/kotlin/generics/Maybe$Some;

    if-eqz v0, :cond_1

    move-object v0, p0

    check-cast v0, Lfx/kotlin/generics/Maybe$Some;

    invoke-virtual {v0}, Lfx/kotlin/generics/Maybe$Some;->getV()Ljava/lang/Object;

    move-result-object v0

    .line 75
    :goto_0
    return-object v0

    .line 72
    :cond_1
    new-instance v0, Lkotlin/NoWhenBranchMatchedException;

    invoke-direct {v0}, Lkotlin/NoWhenBranchMatchedException;-><init>()V

    throw v0
.end method

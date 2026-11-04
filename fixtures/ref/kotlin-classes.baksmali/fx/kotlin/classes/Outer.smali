.class public final Lfx/kotlin/classes/Outer;
.super Ljava/lang/Object;
.source "Classes.kt"


# annotations
.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lfx/kotlin/classes/Outer$Inner;,
        Lfx/kotlin/classes/Outer$Nested;
    }
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u001a\n\u0002\u0018\u0002\n\u0002\u0010\u0000\n\u0000\n\u0002\u0010\u0008\n\u0002\u0008\u0005\n\u0002\u0018\u0002\n\u0002\u0008\u0002\u0018\u00002\u00020\u0001:\u0002\n\u000bB\u000f\u0012\u0006\u0010\u0002\u001a\u00020\u0003\u00a2\u0006\u0004\u0008\u0004\u0010\u0005J\n\u0010\u0008\u001a\u00060\tR\u00020\u0000R\u0011\u0010\u0002\u001a\u00020\u0003\u00a2\u0006\u0008\n\u0000\u001a\u0004\u0008\u0006\u0010\u0007"
    }
    d2 = {
        "Lfx/kotlin/classes/Outer;",
        "",
        "base",
        "",
        "<init>",
        "(I)V",
        "getBase",
        "()I",
        "makeInner",
        "Lfx/kotlin/classes/Outer$Inner;",
        "Nested",
        "Inner"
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
.field private final base:I


# direct methods
.method public constructor <init>(I)V
    .registers 2
    .param p1, "base"    # I

    .line 77
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput p1, p0, Lfx/kotlin/classes/Outer;->base:I

    return-void
.end method


# virtual methods
.method public final getBase()I
    .registers 2

    .line 77
    iget v0, p0, Lfx/kotlin/classes/Outer;->base:I

    return v0
.end method

.method public final makeInner()Lfx/kotlin/classes/Outer$Inner;
    .registers 3

    .line 86
    new-instance v0, Lfx/kotlin/classes/Outer$Inner;

    const/4 v1, 0x1

    invoke-direct {v0, p0, v1}, Lfx/kotlin/classes/Outer$Inner;-><init>(Lfx/kotlin/classes/Outer;I)V

    return-object v0
.end method

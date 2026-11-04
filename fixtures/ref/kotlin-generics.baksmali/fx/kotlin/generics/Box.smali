.class public final Lfx/kotlin/generics/Box;
.super Ljava/lang/Object;
.source "Generics.kt"


# annotations
.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lfx/kotlin/generics/Box$Peek;
    }
.end annotation

.annotation system Ldalvik/annotation/Signature;
    value = {
        "<T::",
        "Ljava/lang/Comparable<",
        "-TT;>;>",
        "Ljava/lang/Object;"
    }
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000 \n\u0002\u0018\u0002\n\u0000\n\u0002\u0010\u000f\n\u0002\u0010\u0000\n\u0002\u0008\u0008\n\u0002\u0010\u000b\n\u0002\u0008\u0004\n\u0002\u0018\u0002\n\u0000\u0018\u0000*\u000e\u0008\u0000\u0010\u0001*\u0008\u0012\u0004\u0012\u0002H\u00010\u00022\u00020\u0003:\u0001\u0012B\u000f\u0012\u0006\u0010\u0004\u001a\u00028\u0000\u00a2\u0006\u0004\u0008\u0005\u0010\u0006J\u0014\u0010\u000b\u001a\u00020\u000c2\u000c\u0010\r\u001a\u0008\u0012\u0004\u0012\u00028\u00000\u0000J0\u0010\u000e\u001a\u0008\u0012\u0004\u0012\u0002H\u000f0\u0000\"\u000e\u0008\u0001\u0010\u000f*\u0008\u0012\u0004\u0012\u0002H\u000f0\u00022\u0012\u0010\u0010\u001a\u000e\u0012\u0004\u0012\u00028\u0000\u0012\u0004\u0012\u0002H\u000f0\u0011R\u001c\u0010\u0004\u001a\u00028\u0000X\u0086\u000e\u00a2\u0006\u0010\n\u0002\u0010\n\u001a\u0004\u0008\u0007\u0010\u0008\"\u0004\u0008\t\u0010\u0006"
    }
    d2 = {
        "Lfx/kotlin/generics/Box;",
        "T",
        "",
        "",
        "value",
        "<init>",
        "(Ljava/lang/Comparable;)V",
        "getValue",
        "()Ljava/lang/Comparable;",
        "setValue",
        "Ljava/lang/Comparable;",
        "isBigger",
        "",
        "other",
        "map",
        "R",
        "f",
        "Lkotlin/Function1;",
        "Peek"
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
.field private value:Ljava/lang/Comparable;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "TT;"
        }
    .end annotation
.end field


# direct methods
.method public constructor <init>(Ljava/lang/Comparable;)V
    .registers 3
    .param p1, "value"    # Ljava/lang/Comparable;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(TT;)V"
        }
    .end annotation

    const-string v0, "value"

    invoke-static {p1, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    .line 25
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput-object p1, p0, Lfx/kotlin/generics/Box;->value:Ljava/lang/Comparable;

    return-void
.end method


# virtual methods
.method public final getValue()Ljava/lang/Comparable;
    .registers 2
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()TT;"
        }
    .end annotation

    .line 25
    iget-object v0, p0, Lfx/kotlin/generics/Box;->value:Ljava/lang/Comparable;

    return-object v0
.end method

.method public final isBigger(Lfx/kotlin/generics/Box;)Z
    .registers 4
    .param p1, "other"    # Lfx/kotlin/generics/Box;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Lfx/kotlin/generics/Box<",
            "TT;>;)Z"
        }
    .end annotation

    const-string v0, "other"

    invoke-static {p1, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    .line 26
    iget-object v0, p0, Lfx/kotlin/generics/Box;->value:Ljava/lang/Comparable;

    iget-object v1, p1, Lfx/kotlin/generics/Box;->value:Ljava/lang/Comparable;

    invoke-interface {v0, v1}, Ljava/lang/Comparable;->compareTo(Ljava/lang/Object;)I

    move-result v0

    if-lez v0, :cond_0

    const/4 v0, 0x1

    goto :goto_0

    :cond_0
    const/4 v0, 0x0

    :goto_0
    return v0
.end method

.method public final map(Lkotlin/jvm/functions/Function1;)Lfx/kotlin/generics/Box;
    .registers 4
    .param p1, "f"    # Lkotlin/jvm/functions/Function1;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "<R::",
            "Ljava/lang/Comparable<",
            "-TR;>;>(",
            "Lkotlin/jvm/functions/Function1<",
            "-TT;+TR;>;)",
            "Lfx/kotlin/generics/Box<",
            "TR;>;"
        }
    .end annotation

    const-string v0, "f"

    invoke-static {p1, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    .line 27
    new-instance v0, Lfx/kotlin/generics/Box;

    iget-object v1, p0, Lfx/kotlin/generics/Box;->value:Ljava/lang/Comparable;

    invoke-interface {p1, v1}, Lkotlin/jvm/functions/Function1;->invoke(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v1

    check-cast v1, Ljava/lang/Comparable;

    invoke-direct {v0, v1}, Lfx/kotlin/generics/Box;-><init>(Ljava/lang/Comparable;)V

    return-object v0
.end method

.method public final setValue(Ljava/lang/Comparable;)V
    .registers 3
    .param p1, "<set-?>"    # Ljava/lang/Comparable;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(TT;)V"
        }
    .end annotation

    const-string v0, "<set-?>"

    invoke-static {p1, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    .line 25
    iput-object p1, p0, Lfx/kotlin/generics/Box;->value:Ljava/lang/Comparable;

    return-void
.end method

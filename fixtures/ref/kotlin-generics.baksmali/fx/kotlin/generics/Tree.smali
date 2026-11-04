.class public final Lfx/kotlin/generics/Tree;
.super Lfx/kotlin/generics/Node;
.source "Generics.kt"


# annotations
.annotation system Ldalvik/annotation/Signature;
    value = {
        "Lfx/kotlin/generics/Node<",
        "Lfx/kotlin/generics/Tree;",
        ">;"
    }
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u000c\n\u0002\u0018\u0002\n\u0002\u0018\u0002\n\u0002\u0008\u0003\u0018\u00002\u0008\u0012\u0004\u0012\u00020\u00000\u0001B\u0007\u00a2\u0006\u0004\u0008\u0002\u0010\u0003J\u0008\u0010\u0004\u001a\u00020\u0000H\u0016"
    }
    d2 = {
        "Lfx/kotlin/generics/Tree;",
        "Lfx/kotlin/generics/Node;",
        "<init>",
        "()V",
        "self"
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

    .line 88
    invoke-direct {p0}, Lfx/kotlin/generics/Node;-><init>()V

    return-void
.end method


# virtual methods
.method public bridge synthetic self()Lfx/kotlin/generics/Node;
    .registers 2

    .line 88
    invoke-virtual {p0}, Lfx/kotlin/generics/Tree;->self()Lfx/kotlin/generics/Tree;

    move-result-object v0

    check-cast v0, Lfx/kotlin/generics/Node;

    return-object v0
.end method

.method public self()Lfx/kotlin/generics/Tree;
    .registers 1

    .line 89
    return-object p0
.end method

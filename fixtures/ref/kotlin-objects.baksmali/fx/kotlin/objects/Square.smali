.class public final Lfx/kotlin/objects/Square;
.super Ljava/lang/Object;
.source "Objects.kt"

# interfaces
.implements Lfx/kotlin/objects/Shape;


# annotations
.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u0014\n\u0002\u0018\u0002\n\u0002\u0018\u0002\n\u0002\u0008\u0003\n\u0002\u0010\u0008\n\u0002\u0008\u0002\u0018\u00002\u00020\u0001B\u0007\u00a2\u0006\u0004\u0008\u0002\u0010\u0003R\u0014\u0010\u0004\u001a\u00020\u0005X\u0096D\u00a2\u0006\u0008\n\u0000\u001a\u0004\u0008\u0006\u0010\u0007"
    }
    d2 = {
        "Lfx/kotlin/objects/Square;",
        "Lfx/kotlin/objects/Shape;",
        "<init>",
        "()V",
        "sides",
        "",
        "getSides",
        "()I"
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
.field private final sides:I


# direct methods
.method public constructor <init>()V
    .registers 2

    .line 147
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 148
    const/4 v0, 0x4

    iput v0, p0, Lfx/kotlin/objects/Square;->sides:I

    .line 147
    return-void
.end method


# virtual methods
.method public getSides()I
    .registers 2

    .line 148
    iget v0, p0, Lfx/kotlin/objects/Square;->sides:I

    return v0
.end method

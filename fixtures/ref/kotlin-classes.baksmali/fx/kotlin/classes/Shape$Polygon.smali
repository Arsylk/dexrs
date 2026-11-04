.class public final Lfx/kotlin/classes/Shape$Polygon;
.super Lfx/kotlin/classes/Shape;
.source "Classes.kt"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/kotlin/classes/Shape;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x19
    name = "Polygon"
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u0012\n\u0002\u0018\u0002\n\u0002\u0018\u0002\n\u0000\n\u0002\u0010\u0008\n\u0002\u0008\u0004\u0018\u00002\u00020\u0001B\u000f\u0012\u0006\u0010\u0002\u001a\u00020\u0003\u00a2\u0006\u0004\u0008\u0004\u0010\u0005R\u0011\u0010\u0002\u001a\u00020\u0003\u00a2\u0006\u0008\n\u0000\u001a\u0004\u0008\u0006\u0010\u0007"
    }
    d2 = {
        "Lfx/kotlin/classes/Shape$Polygon;",
        "Lfx/kotlin/classes/Shape;",
        "sides",
        "",
        "<init>",
        "(I)V",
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
.method public constructor <init>(I)V
    .registers 3
    .param p1, "sides"    # I

    .line 16
    const/4 v0, 0x0

    invoke-direct {p0, v0}, Lfx/kotlin/classes/Shape;-><init>(Lkotlin/jvm/internal/DefaultConstructorMarker;)V

    iput p1, p0, Lfx/kotlin/classes/Shape$Polygon;->sides:I

    return-void
.end method


# virtual methods
.method public final getSides()I
    .registers 2

    .line 16
    iget v0, p0, Lfx/kotlin/classes/Shape$Polygon;->sides:I

    return v0
.end method

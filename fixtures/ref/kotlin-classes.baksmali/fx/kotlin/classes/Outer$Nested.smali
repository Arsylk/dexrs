.class public final Lfx/kotlin/classes/Outer$Nested;
.super Ljava/lang/Object;
.source "Classes.kt"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/kotlin/classes/Outer;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x19
    name = "Nested"
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u0012\n\u0002\u0018\u0002\n\u0002\u0010\u0000\n\u0000\n\u0002\u0010\u0008\n\u0002\u0008\u0005\u0018\u00002\u00020\u0001B\u000f\u0012\u0006\u0010\u0002\u001a\u00020\u0003\u00a2\u0006\u0004\u0008\u0004\u0010\u0005J\u0006\u0010\u0008\u001a\u00020\u0003R\u0011\u0010\u0002\u001a\u00020\u0003\u00a2\u0006\u0008\n\u0000\u001a\u0004\u0008\u0006\u0010\u0007"
    }
    d2 = {
        "Lfx/kotlin/classes/Outer$Nested;",
        "",
        "v",
        "",
        "<init>",
        "(I)V",
        "getV",
        "()I",
        "twice"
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
.field private final v:I


# direct methods
.method public constructor <init>(I)V
    .registers 2
    .param p1, "v"    # I

    .line 78
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput p1, p0, Lfx/kotlin/classes/Outer$Nested;->v:I

    return-void
.end method


# virtual methods
.method public final getV()I
    .registers 2

    .line 78
    iget v0, p0, Lfx/kotlin/classes/Outer$Nested;->v:I

    return v0
.end method

.method public final twice()I
    .registers 2

    .line 79
    iget v0, p0, Lfx/kotlin/classes/Outer$Nested;->v:I

    mul-int/lit8 v0, v0, 0x2

    return v0
.end method

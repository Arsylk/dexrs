.class public final Lfx/kotlin/legacy/Scaler;
.super Ljava/lang/Object;
.source "Legacy.kt"


# annotations
.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u0012\n\u0002\u0018\u0002\n\u0002\u0010\u0000\n\u0000\n\u0002\u0010\u0008\n\u0002\u0008\u0006\u0018\u00002\u00020\u0001B\u000f\u0012\u0006\u0010\u0002\u001a\u00020\u0003\u00a2\u0006\u0004\u0008\u0004\u0010\u0005J\u000e\u0010\u0008\u001a\u00020\u00032\u0006\u0010\t\u001a\u00020\u0003R\u0011\u0010\u0002\u001a\u00020\u0003\u00a2\u0006\u0008\n\u0000\u001a\u0004\u0008\u0006\u0010\u0007"
    }
    d2 = {
        "Lfx/kotlin/legacy/Scaler;",
        "",
        "f",
        "",
        "<init>",
        "(I)V",
        "getF",
        "()I",
        "scale",
        "x"
    }
    k = 0x1
    mv = {
        0x2,
        0x0,
        0x0
    }
    xi = 0x30
.end annotation


# instance fields
.field private final f:I


# direct methods
.method public constructor <init>(I)V
    .registers 2
    .param p1, "f"    # I

    .line 57
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput p1, p0, Lfx/kotlin/legacy/Scaler;->f:I

    return-void
.end method


# virtual methods
.method public final getF()I
    .registers 2

    .line 57
    iget v0, p0, Lfx/kotlin/legacy/Scaler;->f:I

    return v0
.end method

.method public final scale(I)I
    .registers 3
    .param p1, "x"    # I

    .line 58
    iget v0, p0, Lfx/kotlin/legacy/Scaler;->f:I

    mul-int/2addr v0, p1

    return v0
.end method

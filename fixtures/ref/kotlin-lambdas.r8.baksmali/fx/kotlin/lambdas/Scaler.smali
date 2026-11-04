.class public final Lfx/kotlin/lambdas/Scaler;
.super Ljava/lang/Object;
.source "SourceFile"


# annotations
.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u001a\n\u0002\u0018\u0002\n\u0002\u0010\u0000\n\u0000\n\u0002\u0010\u0008\n\u0002\u0008\u0007\n\u0002\u0010\u000e\n\u0002\u0008\u0002\u0018\u00002\u00020\u0001B\u000f\u0012\u0006\u0010\u0002\u001a\u00020\u0003\u00a2\u0006\u0004\u0008\u0004\u0010\u0005J\u000e\u0010\u0008\u001a\u00020\u00032\u0006\u0010\t\u001a\u00020\u0003R\u0011\u0010\u0002\u001a\u00020\u0003\u00a2\u0006\u0008\n\u0000\u001a\u0004\u0008\u0006\u0010\u0007R\u0011\u0010\n\u001a\u00020\u000b8F\u00a2\u0006\u0006\u001a\u0004\u0008\u000c\u0010\r"
    }
    d2 = {
        "Lfx/kotlin/lambdas/Scaler;",
        "",
        "k",
        "",
        "<init>",
        "(I)V",
        "getK",
        "()I",
        "scale",
        "x",
        "label",
        "",
        "getLabel",
        "()Ljava/lang/String;"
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
.field private final k:I


# direct methods
.method public constructor <init>(I)V
    .registers 2

    .line 56
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput p1, p0, Lfx/kotlin/lambdas/Scaler;->k:I

    return-void
.end method


# virtual methods
.method public final getK()I
    .registers 1

    .line 56
    iget p0, p0, Lfx/kotlin/lambdas/Scaler;->k:I

    return p0
.end method

.method public final getLabel()Ljava/lang/String;
    .registers 3

    .line 58
    iget p0, p0, Lfx/kotlin/lambdas/Scaler;->k:I

    new-instance v0, Ljava/lang/StringBuilder;

    const-string v1, "x"

    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method

.method public final scale(I)I
    .registers 2

    .line 57
    iget p0, p0, Lfx/kotlin/lambdas/Scaler;->k:I

    mul-int/2addr p1, p0

    return p1
.end method

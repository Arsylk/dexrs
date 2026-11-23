.class public interface abstract Lfx/kotlin/jvmdefault/Left;
.super Ljava/lang/Object;
.source "Defaults.kt"


# annotations
.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u0014\n\u0002\u0018\u0002\n\u0002\u0010\u0000\n\u0000\n\u0002\u0010\u000e\n\u0000\n\u0002\u0010\u0008\u0008f\u0018\u00002\u00020\u0001J\u0008\u0010\u0002\u001a\u00020\u0003H\u0016J\u0008\u0010\u0004\u001a\u00020\u0005H\u0016\u00f8\u0001\u0000\u0082\u0002\u0006\n\u0004\u0008!0\u0001\u00c0\u0006\u0001"
    }
    d2 = {
        "Lfx/kotlin/jvmdefault/Left;",
        "",
        "side",
        "",
        "depth",
        ""
    }
    k = 0x1
    mv = {
        0x2,
        0x4,
        0x0
    }
    xi = 0x30
.end annotation


# virtual methods
.method public depth()I
    .registers 2

    .line 31
    const/4 v0, 0x1

    return v0
.end method

.method public side()Ljava/lang/String;
    .registers 2

    .line 30
    const-string v0, "left"

    return-object v0
.end method

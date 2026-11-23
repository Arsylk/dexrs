.class public interface abstract Lfx/kotlin/jvmdefault/Mapper;
.super Ljava/lang/Object;
.source "Defaults.kt"


# annotations
.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u0012\n\u0002\u0018\u0002\n\u0002\u0010\u0000\n\u0000\n\u0002\u0010\u0008\n\u0002\u0008\u0002\u0008\u00e6\u0080\u0001\u0018\u00002\u00020\u0001J\u0010\u0010\u0002\u001a\u00020\u00032\u0006\u0010\u0004\u001a\u00020\u0003H&J\u0010\u0010\u0005\u001a\u00020\u00032\u0006\u0010\u0004\u001a\u00020\u0003H\u0016\u00f8\u0001\u0000\u0082\u0002\u0006\n\u0004\u0008!0\u0001\u00c0\u0006\u0001"
    }
    d2 = {
        "Lfx/kotlin/jvmdefault/Mapper;",
        "",
        "map",
        "",
        "x",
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


# virtual methods
.method public abstract map(I)I
.end method

.method public twice(I)I
    .registers 3
    .param p1, "x"    # I

    .line 47
    invoke-interface {p0, p1}, Lfx/kotlin/jvmdefault/Mapper;->map(I)I

    move-result v0

    invoke-interface {p0, v0}, Lfx/kotlin/jvmdefault/Mapper;->map(I)I

    move-result v0

    return v0
.end method

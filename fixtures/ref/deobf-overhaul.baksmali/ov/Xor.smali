.class public final Lov/Xor;
.super Ljava/lang/Object;
.source "Xor.java"


# direct methods
.method private constructor <init>()V
    .registers 1

    .line 5
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 6
    return-void
.end method

.method public static dec(Ljava/lang/String;I)Ljava/lang/String;
    .registers 5
    .param p0, "s"    # Ljava/lang/String;
    .param p1, "k"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "s",
            "k"
        }
    .end annotation

    .line 9
    invoke-virtual {p0}, Ljava/lang/String;->toCharArray()[C

    move-result-object v0

    .line 10
    .local v0, "c":[C
    const/4 v1, 0x0

    .local v1, "i":I
    :goto_0
    array-length v2, v0

    if-ge v1, v2, :cond_0

    .line 11
    aget-char v2, v0, v1

    xor-int/2addr v2, p1

    int-to-char v2, v2

    aput-char v2, v0, v1

    .line 10
    add-int/lit8 v1, v1, 0x1

    goto :goto_0

    .line 13
    .end local v1    # "i":I
    :cond_0
    new-instance v1, Ljava/lang/String;

    invoke-direct {v1, v0}, Ljava/lang/String;-><init>([C)V

    return-object v1
.end method

.method public static enc(Ljava/lang/String;I)Ljava/lang/String;
    .registers 3
    .param p0, "s"    # Ljava/lang/String;
    .param p1, "k"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "s",
            "k"
        }
    .end annotation

    .line 18
    invoke-static {p0, p1}, Lov/Xor;->dec(Ljava/lang/String;I)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method
